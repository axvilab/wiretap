package wiretap

import (
	"bufio"
	"context"
	"errors"
	"fmt"
	"log/slog"
	"net/http"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"time"

	"go.opentelemetry.io/otel/trace"

	"go.laravel.com/db"
	"go.laravel.com/httpclient"
	"go.laravel.com/log"
	"go.laravel.com/queue"
	"go.laravel.com/schedule"
	"go.laravel.com/web"
)

// traceContext is the hidden context value that carries a request's trace into the jobs it
// queues. The framework keeps hidden values in the job's payload and restores them when the
// job runs.
const traceContext = "wiretap_traceparent"

// ownModule is the import path of this module, whose log lines are never recorded.
const ownModule = "github.com/axvilab/wiretap/go/wiretap-laravel"

// requestMiddleware records a request: its headers, query, client IP, status and route. It
// joins the caller's trace when the request sends traceparent, and hands the trace on to the
// jobs the request queues.
type requestMiddleware struct {
	recorder *recorder
}

// Handle records the request around the rest of the stack.
func (m requestMiddleware) Handle(req *web.Request, next web.Next) *web.Response {
	r := m.recorder
	if matchesAny(r.settings.ignorePaths, strings.TrimPrefix(req.URL.Path, "/")) {
		return next(req)
	}

	f := newFrame(kindRequest, "")
	if header := req.Header.Get("traceparent"); header != "" {
		f.continueFrom(header)
	}
	f.method, f.path = req.Method, req.URL.Path

	headers := map[string]any{}
	for name, values := range req.Header {
		headers[strings.ToLower(name)] = strings.Join(values, ", ")
	}
	details := map[string]any{"headers": headers, "ip": req.IP()}
	r.redactor.redact(details)
	if req.URL.RawQuery != "" {
		details["query"] = r.redactor.query(req.URL.RawQuery)
	}
	f.attributes["request"] = details
	f.attributes["request_id"] = req.ID()

	ctx := context.WithValue(req.Context(), frameKey{}, f)
	ctx = log.WithHidden(ctx, traceContext, f.traceparent())
	res := next(req.WithContext(ctx))

	f.with(func(f *frame) {
		status := http.StatusOK
		if res != nil && res.Status != 0 {
			status = res.Status
		}
		f.status = &status
		f.name = f.method + " " + f.path
		if route := req.Route(); route.URI != "" {
			f.name = f.method + " " + route.URI
			f.attributes["route"] = route.URI
			if route.Name != "" {
				f.attributes["route_name"] = route.Name
			}
		}
	})
	r.push(f)

	return res
}

// continueJob joins the trace of the request that queued the job, which the job's hidden
// context carries.
func continueJob(ctx context.Context, f *frame) {
	if traceparent, ok := log.Hidden[string](ctx, traceContext); ok {
		f.continueFrom(traceparent)
	}
}

// work is what a context's log entries say it runs for: the framework tags the context of a
// command, a job and a scheduled task with their names.
type work struct {
	command, job, jobID, task string
}

type workKey struct{}

// entryProbe is a log handler that keeps the context attributes [web.LogHandler] adds to a
// record, the only public way to read them.
type entryProbe struct{}

func (entryProbe) Enabled(context.Context, slog.Level) bool { return true }

func (entryProbe) Handle(ctx context.Context, record slog.Record) error {
	if w, ok := ctx.Value(workKey{}).(*work); ok {
		record.Attrs(func(attr slog.Attr) bool {
			switch attr.Key {
			case "command":
				w.command = attr.Value.String()
			case "job":
				w.job = attr.Value.String()
			case "job_id":
				w.jobID = attr.Value.String()
			case "task":
				w.task = attr.Value.String()
			}
			return true
		})
	}

	return nil
}

func (p entryProbe) WithAttrs([]slog.Attr) slog.Handler { return p }
func (p entryProbe) WithGroup(string) slog.Handler      { return p }

var probe = web.LogHandler(entryProbe{})

// workOf reads what ctx runs for from its log entries.
func workOf(ctx context.Context) work {
	var w work
	// A span that doesn't record keeps the probe from adding an event to the app's own span.
	ctx = trace.ContextWithSpanContext(ctx, trace.SpanContextFromContext(ctx))
	_ = probe.Handle(context.WithValue(ctx, workKey{}, &w), slog.Record{})

	return w
}

// Queries records each query the application runs, with the file and line that made it. Set it
// as the application's QueryListener:
//
//	QueryListener: wiretap.Queries,
//
// Laravel calls it after every query that succeeds, in the goroutine that ran the query.
func Queries(ctx context.Context, q db.ExecutedQuery) {
	r := active.Load()
	if r == nil {
		return
	}
	r.listening.Store(true)
	f := r.frameOf(ctx)
	if f == nil {
		return
	}

	kind := spanQuery
	if isTransaction(q.SQL) {
		kind = spanTransaction
	}
	span := ended(kind, q.SQL, q.Duration)
	if q.Connection != "" {
		span.attributes["connection"] = q.Connection
	}
	span.attributes["dialect"] = q.Dialect.String()
	span.location = r.appCaller()
	f.record(span, r.settings.maxEvents)
}

func isTransaction(sql string) bool {
	word, _, _ := strings.Cut(strings.TrimSpace(sql), " ")
	for _, verb := range []string{"BEGIN", "COMMIT", "ROLLBACK", "SAVEPOINT", "RELEASE", "START"} {
		if strings.EqualFold(word, verb) {
			return true
		}
	}

	return false
}

// HTTP passes the trace on to the services the application calls, in a traceparent header, so
// a service that sends to Wiretap too joins the trace. Set it as the application's HTTP:
//
//	HTTP: wiretap.HTTP,
//
// or call it from your own:
//
//	HTTP: func(client *httpclient.Client) *httpclient.Client {
//		return wiretap.HTTP(client).Timeout(10 * time.Second)
//	},
func HTTP(client *httpclient.Client) *httpclient.Client {
	return client.BeforeSending(func(req *http.Request) error {
		r := active.Load()
		if r == nil || req.Header.Get("traceparent") != "" {
			return nil
		}
		if f := r.frameOf(req.Context()); f != nil {
			req.Header.Set("traceparent", f.traceparent())
		}
		return nil
	})
}

// Dump sends value to Wiretap, shown in the trace of the request, job or command that ctx
// belongs to, with the file and line, and returns it. Nothing is printed. An optional label
// names it:
//
//	total := wiretap.Dump(r, order.Total, "order total")
func Dump[T any](ctx context.Context, value T, label ...string) T {
	r := active.Load()
	if r == nil {
		return value
	}
	name := "wiretap"
	if len(label) > 0 && label[0] != "" {
		name = label[0]
	}
	span := newRecorded(spanDump, name)
	span.attributes["value"] = fmt.Sprintf("%+v", value)
	if _, file, line, ok := runtime.Caller(1); ok {
		span.location = r.relative(file) + ":" + strconv.Itoa(line)
	}
	r.keep(ctx, span)

	return value
}

// reportError records a failure the framework reports: a server error, a panic, a failed job,
// task or command.
func (r *recorder) reportError(ctx context.Context, err error) {
	f := r.frameOf(ctx)
	if f == nil {
		return
	}

	class := errorType(err)
	span := newRecorded(spanException, class)
	span.failed = true
	span.attributes["message"] = err.Error()
	if panicked, ok := errors.AsType[*web.PanicError](err); ok {
		frames := r.stackFrames(panicked.Stack)
		span.attributes["trace"] = frames
		for _, frame := range frames {
			if frame["in_app"] == true {
				span.location = fmt.Sprintf("%s:%d", frame["file"], frame["line"])
				break
			}
		}
	}
	f.with(func(f *frame) {
		if span.location == "" {
			span.location = f.errorPlace
		}
		f.errorPlace = ""
		if f.err == "" {
			f.err = class + ": " + err.Error()
		}
	})
	f.record(span, r.settings.maxEvents)
}

// errorType names err's type, such as *db.QueryError, looking through the wrapping that
// fmt.Errorf and web.Fail add, as the framework's own error lines do.
func errorType(err error) string {
	for {
		next := errors.Unwrap(err)
		if next == nil {
			return fmt.Sprintf("%T", err)
		}
		switch err.(type) {
		case *web.Error:
		default:
			if name := fmt.Sprintf("%T", err); name != "*fmt.wrapError" {
				return name
			}
		}
		err = next
	}
}

// respond records the field errors of invalid input from a rendered error response.
func (r *recorder) respond(req *web.Request, _ *web.Response, err error) *web.Response {
	if invalid, ok := errors.AsType[*web.InputError](err); ok {
		span := newRecorded(spanValidation, "validation")
		errs := map[string]any{}
		for _, field := range invalid.Fields {
			errs[field.Field] = field.Messages
		}
		span.attributes["errors"] = errs
		r.keep(req.Context(), span)
	}

	return nil
}

// jobProcessed ends a job's attempt: its outcome and error, and the trace of the request that
// queued it.
func (r *recorder) jobProcessed(ctx context.Context, e queue.JobProcessed) error {
	f := r.close(kindJob+":"+string(e.Job.ID), func() *frame {
		f := newFrame(kindJob, e.Job.Name)
		continueJob(ctx, f)
		return f
	})
	f.with(func(f *frame) {
		f.name = e.Job.Name
		f.started = time.Now().Add(-e.Duration)
		f.attributes["job_id"] = string(e.Job.ID)
		f.attributes["connection"] = e.Job.Connection
		f.attributes["queue"] = e.Job.Queue
		f.attributes["attempt"] = e.Job.Attempt
		f.attributes["job_status"] = e.Outcome.String()
		if e.Err != nil && f.err == "" {
			f.err = e.Err.Error()
		}
	})
	r.push(f)

	return nil
}

// taskStarting opens a scheduled task's frame.
func (r *recorder) taskStarting(_ context.Context, e schedule.TaskStarting) error {
	r.opened(kindSchedule+":"+e.Task.Name, func() *frame {
		return newFrame(kindSchedule, e.Task.Name)
	})

	return nil
}

// taskFinished ends a scheduled task: its exit code and error.
func (r *recorder) taskFinished(_ context.Context, e schedule.TaskFinished) error {
	result := e.Result
	f := r.close(kindSchedule+":"+result.Task.Name, func() *frame {
		return newFrame(kindSchedule, result.Task.Name)
	})
	f.with(func(f *frame) {
		f.attributes["exit_code"] = result.ExitCode
		f.attributes["expression"] = result.Task.Expression
		if result.Task.Command != "" {
			f.attributes["command"] = result.Task.Command
		}
		if result.Err != nil && f.err == "" {
			f.err = result.Err.Error()
		}
	})
	r.push(f)

	return nil
}

// commandFinished ends the frame of the command ctx runs, then sends what is left, as the
// process is about to exit.
func (r *recorder) commandFinished(ctx context.Context, exitCode int, duration time.Duration) {
	if name := workOf(ctx).command; name != "" && !r.ignoredCommand(name) {
		f := r.close(kindCommand+":"+name, func() *frame {
			return newFrame(kindCommand, name)
		})
		f.with(func(f *frame) {
			f.status = &exitCode
			f.started = time.Now().Add(-duration)
		})
		r.push(f)
	}
	r.sender.flush(flushTimeout)
}

// appCaller returns the file and line of the first caller that belongs to the application:
// not the framework, this package, the standard library or another module.
func (r *recorder) appCaller() string {
	pcs := make([]uintptr, 64)
	frames := runtime.CallersFrames(pcs[:runtime.Callers(3, pcs)])
	for {
		frame, more := frames.Next()
		// The framework's own queries, such as a migration's bookkeeping, start at main.
		if frame.Function == "main.main" {
			return ""
		}
		if inApp(frame.Function, frame.File) {
			return r.relative(frame.File) + ":" + strconv.Itoa(frame.Line)
		}
		if !more {
			return ""
		}
	}
}

var goroot = runtime.GOROOT()

// inApp reports whether a function belongs to the application.
func inApp(function, file string) bool {
	if file == "" || isFramework(function) {
		return false
	}
	if isOwn(function, file) {
		return false
	}
	if strings.Contains(file, "/pkg/mod/") || (goroot != "" && strings.HasPrefix(file, goroot+"/")) {
		return false
	}

	// Built with -trimpath, a module's files name its version, and the standard library's
	// files are known by their functions.
	if filepath.IsAbs(file) {
		return true
	}
	for _, std := range []string{"runtime.", "reflect.", "sync.", "context.", "database/sql.", "net/http.", "log/slog.", "testing."} {
		if strings.HasPrefix(function, std) {
			return false
		}
	}

	return !strings.Contains(file, "@v")
}

// relative returns file relative to the application's directory, when it is inside it.
func (r *recorder) relative(file string) string {
	if r.workDir == "" {
		return file
	}
	if rel, err := filepath.Rel(r.workDir, file); err == nil && !strings.HasPrefix(rel, "..") {
		return filepath.ToSlash(rel)
	}

	return file
}

// stackFrames reads a panic's stack, as runtime/debug.Stack writes it, into frames from the
// innermost out.
func (r *recorder) stackFrames(stack []byte) []map[string]any {
	var frames []map[string]any
	var function string
	scanner := bufio.NewScanner(strings.NewReader(string(stack)))
	for scanner.Scan() {
		line := scanner.Text()
		if !strings.HasPrefix(line, "\t") {
			function = line
			if at := strings.LastIndex(function, "("); at > 0 {
				function = function[:at]
			}
			continue
		}
		place, _, _ := strings.Cut(strings.TrimSpace(line), " +0x")
		at := strings.LastIndex(place, ":")
		if at < 0 || function == "" {
			continue
		}
		file := place[:at]
		number, _ := strconv.Atoi(place[at+1:])
		frames = append(frames, map[string]any{
			"function": function,
			"file":     r.relative(file),
			"line":     number,
			"in_app":   inApp(function, file),
		})
		function = ""
	}

	return frames
}

// isFramework reports whether a function belongs to Laravel Go, such as
// go.laravel.com/db.(*DB).finish, or go%2elaravel%2ecom.(*App).finishCommand in its root
// package, whose dots the runtime escapes.
func isFramework(function string) bool {
	return strings.HasPrefix(function, "go.laravel.com/") || strings.HasPrefix(function, "go%2elaravel%2ecom.")
}

// isOwn reports whether a function belongs to this package. Its tests stand in for an
// application.
func isOwn(function, file string) bool {
	return strings.HasPrefix(function, ownModule) && !strings.HasSuffix(file, "_test.go")
}

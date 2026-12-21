package wiretap

import (
	"context"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"net/http/httptest"
	"os"
	"runtime/debug"
	"strings"
	"testing"
	"time"

	"go.laravel.com/log"
	"go.laravel.com/queue"
	"go.laravel.com/validation"
	"go.laravel.com/web"
)

// testRecorder is a recorder whose sender doesn't run, so a test reads what it would send.
func testRecorder(t *testing.T) *recorder {
	t.Helper()
	s := testSettings()
	b := newBuffer(100)
	r := &recorder{
		settings: s,
		redactor: newRedactor(s.maskFields),
		buffer:   b,
		sender:   newSender(b, &s, "shop"),
		open:     map[string]*frame{},
	}
	r.workDir, _ = os.Getwd()
	active.Store(r)
	t.Cleanup(func() { active.Store(nil) })

	return r
}

// testLogger is a logger whose application handler writes info and above, wrapped by Wiretap's.
func testLogger(r *recorder) *slog.Logger {
	return slog.New(r.logHandler(slog.NewTextHandler(io.Discard, &slog.HandlerOptions{Level: slog.LevelInfo})))
}

func spanNamed(t *testing.T, spans []spanOut, kind string) spanOut {
	t.Helper()
	for _, span := range spans {
		if span.Kind == kind {
			return span
		}
	}
	t.Fatalf("no %s span in %+v", kind, spans)

	return spanOut{}
}

func TestARequestIsRecordedWithItsSpansAndSecretsMasked(t *testing.T) {
	r := testRecorder(t)
	logger := testLogger(r)
	http := httptest.NewRequest("POST", "/orders?api_token=e2e&page=2", nil)
	http.Header.Set("Authorization", "Bearer abc")
	http.Header.Set("Traceparent", "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")

	res := requestMiddleware{r}.Handle(web.NewRequest(http), func(req *web.Request) *web.Response {
		Dump(req, 5, "order count")
		logger.InfoContext(req, "Listed the orders", "api_token", "secret", slog.Group("order", "id", 7))
		logger.DebugContext(req, "Not written, not recorded")
		return web.Text("ok")
	})

	batch := r.buffer.take()
	if res.Status != 200 || len(batch) != 1 {
		t.Fatalf("status %d, batch %v", res.Status, batch)
	}
	trace := batch[0].trace
	if trace.Name != "POST /orders" || *trace.Status != 200 || trace.TraceID != "4bf92f3577b34da6a3ce929d0e0e4736" || trace.ParentSpanID != "00f067aa0ba902b7" {
		t.Fatalf("trace = %+v", trace)
	}
	request := trace.Attributes["request"].(map[string]any)
	if request["headers"].(map[string]any)["authorization"] != mask || request["query"] != "api_token=***&page=2" {
		t.Fatalf("request = %v", request)
	}

	if len(batch[0].spans) != 2 {
		t.Fatalf("spans = %+v", batch[0].spans)
	}
	dump := spanNamed(t, batch[0].spans, spanDump)
	if dump.Name != "order count" || dump.Attributes["value"] != "5" || !strings.HasPrefix(dump.Location, "hooks_test.go:") {
		t.Fatalf("dump = %+v", dump)
	}
	line := spanNamed(t, batch[0].spans, spanLog)
	context := line.Attributes["context"].(map[string]any)
	if line.Name != "Listed the orders" || context["api_token"] != mask || context["order"].(map[string]any)["id"] != int64(7) {
		t.Fatalf("log = %+v", line)
	}
	if line.Attributes["level"] != "info" || !strings.HasPrefix(line.Location, "hooks_test.go:") {
		t.Fatalf("log = %+v", line)
	}
}

func TestIgnoredPathsAreNotRecorded(t *testing.T) {
	r := testRecorder(t)
	r.settings.ignorePaths = []string{"health/*"}

	requestMiddleware{r}.Handle(web.NewRequest(httptest.NewRequest("GET", "/health/db", nil)), func(*web.Request) *web.Response {
		return web.Text("ok")
	})

	if batch := r.buffer.take(); len(batch) != 0 {
		t.Fatalf("batch = %v", batch)
	}
}

func TestQueriesAreRecordedWithTheirPlace(t *testing.T) {
	r := testRecorder(t)
	f := newFrame(kindRequest, "")
	ctx := context.WithValue(context.Background(), frameKey{}, f)

	queries(ctx)

	if len(f.spans) != 2 || f.spans[0].kind != spanTransaction || f.spans[1].kind != spanQuery {
		t.Fatalf("spans = %+v", f.spans)
	}
	if !strings.HasPrefix(f.spans[1].location, "hooks_test.go:") || f.spans[1].duration != time.Millisecond {
		t.Fatalf("query = %+v", f.spans[1])
	}
	if !r.listening.Load() {
		t.Fatal("the query listener wasn't noted")
	}
}

func queries(ctx context.Context) {
	Queries(ctx, dbQuery("BEGIN"))
	Queries(ctx, dbQuery("select * from orders where id = ?"))
}

func TestAPanicIsAnExceptionWithItsStack(t *testing.T) {
	r := testRecorder(t)
	f := newFrame(kindRequest, "")
	ctx := context.WithValue(context.Background(), frameKey{}, f)

	r.reportError(ctx, &web.PanicError{Value: "boom", Stack: debug.Stack()})

	span := f.spans[0]
	frames := span.attributes["trace"].([]map[string]any)
	if span.kind != spanException || span.name != "*web.PanicError" || !span.failed || len(frames) == 0 {
		t.Fatalf("span = %+v", span)
	}
	if !strings.HasPrefix(span.location, "hooks_test.go:") || f.err != "*web.PanicError: panic: boom" {
		t.Fatalf("location %q, error %q", span.location, f.err)
	}
}

type orderError struct{}

func (orderError) Error() string { return "no such order" }

func TestErrorsAreNamedByTheirOwnType(t *testing.T) {
	wrapped := &web.Error{Status: 500, Err: fmt.Errorf("loading: %w", orderError{})}
	if got := errorType(wrapped); got != "wiretap.orderError" {
		t.Fatalf("type = %s", got)
	}
	if got := errorType(errors.New("x")); got != "*errors.errorString" {
		t.Fatalf("type = %s", got)
	}
}

func TestInvalidInputIsAValidationSpan(t *testing.T) {
	r := testRecorder(t)
	f := newFrame(kindRequest, "")
	req := web.NewRequest(httptest.NewRequest("POST", "/", nil))
	req = req.WithContext(context.WithValue(req.Context(), frameKey{}, f))
	var invalid validation.Errors
	invalid.Add("total", "The total must be positive.")

	r.respond(req, nil, &web.InputError{Fields: invalid})

	errs := f.spans[0].attributes["errors"].(map[string]any)
	if f.spans[0].kind != spanValidation || errs["total"].([]string)[0] != "The total must be positive." {
		t.Fatalf("span = %+v", f.spans[0])
	}
}

func TestAJobJoinsTheTraceOfTheRequestThatQueuedIt(t *testing.T) {
	r := testRecorder(t)
	ctx := log.WithHidden(context.Background(), traceContext, "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")

	_ = r.jobProcessed(ctx, queue.JobProcessed{
		Job:      queue.JobInfo{ID: "j1", Name: "app/jobs.ShipOrder", Connection: "database", Queue: "default", Attempt: 1},
		Outcome:  queue.Failed,
		Duration: time.Second,
		Err:      errors.New("no stock"),
	})

	batch := r.buffer.take()
	trace := batch[0].trace
	if trace.Kind != kindJob || trace.Name != "app/jobs.ShipOrder" || trace.TraceID != "4bf92f3577b34da6a3ce929d0e0e4736" {
		t.Fatalf("trace = %+v", trace)
	}
	if trace.Attributes["job_status"] != "failed" || trace.Error != "no stock" || trace.DurationMS < 1000 {
		t.Fatalf("trace = %+v", trace)
	}
}

func TestOnlyTheApplicationsFramesAreItsOwn(t *testing.T) {
	cases := []struct {
		function, file string
		want           bool
	}{
		{"app/routes.orders", "/srv/app/routes/api.go", true},
		{"go.laravel.com/db.(*DB).finish", "/go/pkg/mod/go.laravel.com@v0.4.0/db/db.go", false},
		{"go%2elaravel%2ecom.(*App).finishCommand", "/go/pkg/mod/go.laravel.com@v0.4.0/command.go", false},
		{"github.com/jackc/pgx/v5.(*Conn).Query", "/go/pkg/mod/github.com/jackc/pgx/v5@v5.12.0/conn.go", false},
		{"runtime.goexit", "runtime/asm_amd64.s", false},
		{"app/routes.orders", "app/routes/api.go", true},
	}
	for _, c := range cases {
		if got := inApp(c.function, c.file); got != c.want {
			t.Errorf("inApp(%q, %q) = %v", c.function, c.file, got)
		}
	}
}

func TestTransactionsAreToldByTheirVerb(t *testing.T) {
	for sql, want := range map[string]bool{"BEGIN": true, "  savepoint sp1": true, "RELEASE SAVEPOINT sp1": true, "SELECT 1": false, "begins_with_a_column": false} {
		if isTransaction(sql) != want {
			t.Errorf("isTransaction(%q) != %v", sql, want)
		}
	}
}

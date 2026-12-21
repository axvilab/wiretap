package wiretap

import (
	"context"
	"encoding/json"
	"fmt"
	"log/slog"
	"math"
	"runtime"
	"strconv"
	"strings"
	"time"
)

// logHandler wraps the application's log handler. It passes every record on as before, and
// turns the framework's own lines (cache calls, outgoing requests, mail, the end of a command)
// and the application's log lines into spans.
type logHandler struct {
	recorder *recorder
	next     slog.Handler
	// attrs are the attributes added with WithAttrs, each under the groups open when it came.
	attrs []groupedAttr
	// groups are the groups opened with WithGroup.
	groups []string
}

type groupedAttr struct {
	groups []string
	attr   slog.Attr
}

func (r *recorder) logHandler(next slog.Handler) slog.Handler {
	return &logHandler{recorder: r, next: next}
}

// Enabled is true at every level: the framework writes the lines Wiretap needs at debug, which
// the application's own level may leave out. Handle passes on only what next takes.
func (h *logHandler) Enabled(context.Context, slog.Level) bool {
	return true
}

// Handle passes the record on, when the next handler takes its level, and records it.
func (h *logHandler) Handle(ctx context.Context, record slog.Record) error {
	var err error
	written := h.next.Enabled(ctx, record.Level)
	if written {
		err = h.next.Handle(ctx, record)
	}
	h.record(ctx, record, written)

	return err
}

func (h *logHandler) WithAttrs(attrs []slog.Attr) slog.Handler {
	c := *h
	c.next = h.next.WithAttrs(attrs)
	c.attrs = append([]groupedAttr(nil), h.attrs...)
	for _, attr := range attrs {
		c.attrs = append(c.attrs, groupedAttr{groups: h.groups, attr: attr})
	}

	return &c
}

func (h *logHandler) WithGroup(name string) slog.Handler {
	if name == "" {
		return h
	}
	c := *h
	c.next = h.next.WithGroup(name)
	c.groups = append(append([]string(nil), h.groups...), name)

	return &c
}

func (h *logHandler) record(ctx context.Context, record slog.Record, written bool) {
	r := h.recorder
	function, file, line := caller(record.PC)
	if isOwn(function, file) {
		return
	}
	fields := h.fields(record)

	if isFramework(function) {
		h.framework(ctx, record, function, fields)
		return
	}
	if !written {
		return
	}
	span := logSpan(record, fields, function, r.redactor)
	if file != "" {
		span.location = r.relative(file) + ":" + strconv.Itoa(line)
	}
	r.keep(ctx, span)
}

// framework records the framework's own lines that tell what happened: the end of a command,
// cache calls, outgoing requests, mail and, without the query listener, queries. Its warnings
// and errors are kept as log lines.
func (h *logHandler) framework(ctx context.Context, record slog.Record, function string, fields map[string]any) {
	r := h.recorder
	message := record.Message
	took := duration(fields["duration_ms"])

	switch {
	case message == "command finished":
		code, _ := fields["exit_code"].(int64)
		r.commandFinished(ctx, int(code), took)
	case strings.HasPrefix(message, "cache "):
		operation, ok := cacheOperations[message]
		if !ok {
			return
		}
		span := newRecorded(spanCache, text(fields["key"]))
		span.attributes["operation"] = operation
		span.attributes["store"] = text(fields["store"])
		if operation == "get" {
			span.attributes["hit"] = message == "cache hit"
		}
		r.keep(ctx, span)
	case message == "mail sent":
		span := newRecorded(spanMail, "send via "+text(fields["mailer"]))
		span.attributes["operation"] = "send"
		span.attributes["mailer"] = text(fields["mailer"])
		span.attributes["message_id"] = text(fields["id"])
		if mailable := text(fields["mailable"]); mailable != "" {
			span.attributes["mailable"] = mailable
		}
		r.keep(ctx, span)
	case strings.HasPrefix(function, "go.laravel.com/httpclient."):
		target, failed := strings.CutSuffix(message, " failed")
		if !failed {
			target = message[:max(strings.LastIndex(message, " "), 0)]
		}
		method, url, _ := strings.Cut(target, " ")
		span := ended(spanHTTP, target, took)
		span.attributes["method"] = method
		span.attributes["url"] = url
		if status, ok := fields["status"].(int64); ok {
			span.attributes["status"] = status
			span.failed = status >= 500
		} else {
			span.attributes["error"] = text(fields["error"])
			span.failed = true
		}
		r.keep(ctx, span)
	case message == "query" && strings.HasPrefix(function, "go.laravel.com/db."):
		if r.listening.Load() {
			return
		}
		sql := text(fields["sql"])
		kind := spanQuery
		if isTransaction(sql) {
			kind = spanTransaction
		}
		span := ended(kind, sql, took)
		span.attributes["dialect"] = text(fields["dialect"])
		span.location = r.appCaller()
		r.keep(ctx, span)
	case record.Level >= slog.LevelWarn:
		if record.Level >= slog.LevelError {
			if place := text(fields["location"]); place != "" {
				if f := r.frameOf(ctx); f != nil {
					f.with(func(f *frame) { f.errorPlace = r.relative(place) })
				}
			}
		}
		r.keep(ctx, logSpan(record, fields, function, r.redactor))
	}
}

var cacheOperations = map[string]string{
	"cache hit":       "get",
	"cache missed":    "get",
	"cache written":   "put",
	"cache forgotten": "forget",
	"cache flushed":   "flush",
}

// logSpan is a log line as a span: its message, level, package and fields, with secrets masked.
func logSpan(record slog.Record, fields map[string]any, function string, r redactor) recorded {
	span := newRecorded(spanLog, record.Message)
	if !record.Time.IsZero() {
		span.startedAt = record.Time
	}
	span.attributes["level"] = levelName(record.Level)
	if target := packageOf(function); target != "" {
		span.attributes["target"] = target
	}
	span.failed = record.Level >= slog.LevelError
	if len(fields) > 0 {
		r.redact(fields)
		span.attributes["context"] = fields
	}

	return span
}

// fields returns the record's attributes, with those of WithAttrs, as JSON values.
func (h *logHandler) fields(record slog.Record) map[string]any {
	fields := map[string]any{}
	for _, grouped := range h.attrs {
		put(fields, grouped.groups, grouped.attr)
	}
	record.Attrs(func(attr slog.Attr) bool {
		put(fields, h.groups, attr)
		return true
	})

	return fields
}

// put adds attr to fields under groups.
func put(fields map[string]any, groups []string, attr slog.Attr) {
	for _, group := range groups {
		inner, ok := fields[group].(map[string]any)
		if !ok {
			inner = map[string]any{}
			fields[group] = inner
		}
		fields = inner
	}
	value := attr.Value.Resolve()
	if value.Kind() == slog.KindGroup {
		if attr.Key == "" {
			for _, inner := range value.Group() {
				put(fields, nil, inner)
			}
			return
		}
		inner := map[string]any{}
		for _, a := range value.Group() {
			put(inner, nil, a)
		}
		fields[attr.Key] = inner
		return
	}
	if attr.Key != "" {
		fields[attr.Key] = jsonValue(value)
	}
}

// jsonValue returns a log value as a plain JSON value, so secrets in it can be masked.
func jsonValue(value slog.Value) any {
	switch value.Kind() {
	case slog.KindString:
		return value.String()
	case slog.KindInt64:
		return value.Int64()
	case slog.KindUint64:
		return value.Uint64()
	case slog.KindFloat64:
		if f := value.Float64(); !math.IsNaN(f) && !math.IsInf(f, 0) {
			return f
		}
		return value.String()
	case slog.KindBool:
		return value.Bool()
	case slog.KindDuration:
		return milliseconds(value.Duration())
	case slog.KindTime:
		return value.Time().Format(time.RFC3339Nano)
	}

	switch v := value.Any().(type) {
	case error:
		return v.Error()
	case fmt.Stringer:
		return v.String()
	default:
		raw, err := json.Marshal(v)
		if err != nil {
			return fmt.Sprintf("%+v", v)
		}
		var plain any
		if json.Unmarshal(raw, &plain) != nil {
			return string(raw)
		}
		return plain
	}
}

// text returns a field's value as text.
func text(value any) string {
	switch value := value.(type) {
	case nil:
		return ""
	case string:
		return value
	default:
		return fmt.Sprint(value)
	}
}

// duration reads a duration_ms field.
func duration(value any) time.Duration {
	switch value := value.(type) {
	case float64:
		return time.Duration(value * float64(time.Millisecond))
	case int64:
		return time.Duration(value) * time.Millisecond
	}

	return 0
}

func levelName(level slog.Level) string {
	switch {
	case level >= slog.LevelError:
		return "error"
	case level >= slog.LevelWarn:
		return "warning"
	case level >= slog.LevelInfo:
		return "info"
	}

	return "debug"
}

// caller returns the function, file and line of a log call.
func caller(pc uintptr) (function, file string, line int) {
	if pc == 0 {
		return "", "", 0
	}
	frame, _ := runtime.CallersFrames([]uintptr{pc}).Next()

	return frame.Function, frame.File, frame.Line
}

// packageOf returns the import path of a function's package, such as app/handlers/orders.
func packageOf(function string) string {
	slash := strings.LastIndex(function, "/")
	if dot := strings.Index(function[slash+1:], "."); dot >= 0 {
		return function[:slash+1+dot]
	}

	return function
}

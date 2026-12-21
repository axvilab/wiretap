package wiretap

import (
	"crypto/rand"
	"encoding/hex"
	"math"
	"os"
	"strings"
	"sync"
	"time"
)

// What a trace is, as the server names it.
const (
	kindRequest  = "request"
	kindJob      = "job"
	kindCommand  = "command"
	kindSchedule = "schedule"
)

// What a span inside a trace is, as the server names it.
const (
	spanQuery       = "query"
	spanTransaction = "transaction"
	spanCache       = "cache"
	spanHTTP        = "http"
	spanMail        = "mail"
	spanLog         = "log"
	spanException   = "exception"
	spanValidation  = "validation"
	spanDump        = "dump"
)

// traceOut is a trace as format v2 sends it.
type traceOut struct {
	TraceID      string         `json:"trace_id"`
	SpanID       string         `json:"span_id"`
	ParentSpanID string         `json:"parent_span_id,omitempty"`
	Kind         string         `json:"kind"`
	Name         string         `json:"name"`
	Method       string         `json:"method,omitempty"`
	Path         string         `json:"path,omitempty"`
	Status       *int           `json:"status,omitempty"`
	StartedAt    float64        `json:"started_at"`
	DurationMS   float64        `json:"duration_ms"`
	Error        string         `json:"error,omitempty"`
	Attributes   map[string]any `json:"attributes"`
}

// spanOut is a span as format v2 sends it.
type spanOut struct {
	TraceID      string         `json:"trace_id"`
	SpanID       string         `json:"span_id"`
	ParentSpanID string         `json:"parent_span_id"`
	Kind         string         `json:"kind"`
	Name         string         `json:"name"`
	StartedAt    float64        `json:"started_at"`
	DurationMS   float64        `json:"duration_ms"`
	Status       string         `json:"status"`
	Location     string         `json:"location,omitempty"`
	Attributes   map[string]any `json:"attributes"`
}

// finished is a finished trace with its spans, waiting to be sent.
type finished struct {
	trace traceOut
	spans []spanOut
}

// recorded is something that happened inside a frame, before it gets its ids.
type recorded struct {
	kind       string
	name       string
	startedAt  time.Time
	duration   time.Duration
	failed     bool
	location   string
	attributes map[string]any
}

// newRecorded is a span that happened now.
func newRecorded(kind, name string) recorded {
	return recorded{kind: kind, name: name, startedAt: time.Now(), attributes: map[string]any{}}
}

// ended is a span that took duration and ended now.
func ended(kind, name string, duration time.Duration) recorded {
	r := newRecorded(kind, name)
	r.startedAt = r.startedAt.Add(-duration)
	r.duration = duration

	return r
}

// frame is a request, job, command or scheduled task being recorded.
type frame struct {
	mu sync.Mutex
	// done is set once the frame is sent; what comes later is left out.
	done bool

	kind         string
	traceID      string
	spanID       string
	parentSpanID string
	name         string
	method       string
	path         string
	status       *int
	started      time.Time
	attributes   map[string]any
	err          string
	spans        []recorded
	dropped      map[string]int
	// errorPlace is where the framework's last error line says the failure happened.
	errorPlace string
}

func newFrame(kind, name string) *frame {
	return &frame{
		kind:       kind,
		name:       name,
		traceID:    newTraceID(),
		spanID:     newSpanID(),
		started:    time.Now(),
		attributes: map[string]any{},
		dropped:    map[string]int{},
	}
}

// with runs change on the frame, unless it has been sent.
func (f *frame) with(change func(f *frame)) {
	f.mu.Lock()
	defer f.mu.Unlock()
	if !f.done {
		change(f)
	}
}

// record keeps a span, or only counts it once the frame holds max of them. Exceptions are
// always kept.
func (f *frame) record(r recorded, max int) {
	f.with(func(f *frame) {
		if len(f.spans) >= max && r.kind != spanException {
			f.dropped[r.kind]++
			return
		}
		f.spans = append(f.spans, r)
	})
}

// traceparent is the W3C traceparent that continues this frame.
func (f *frame) traceparent() string {
	return "00-" + f.traceID + "-" + f.spanID + "-01"
}

// continueFrom joins the trace that traceparent names, as the frame's parent.
func (f *frame) continueFrom(traceparent string) {
	if traceID, spanID, ok := parseTraceparent(traceparent); ok {
		f.traceID, f.parentSpanID = traceID, spanID
	}
}

// finish turns the frame into format v2, or returns nil when it is not sent: the trace is
// sampled out, or the frame was sent already.
func (f *frame) finish(s *settings, r redactor) *finished {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.done {
		return nil
	}
	f.done = true
	if !keeps(f.traceID, s.sample) {
		return nil
	}

	if len(f.dropped) > 0 {
		f.attributes["dropped_events"] = f.dropped
	}
	f.attributes["pid"] = os.Getpid()
	r.redact(f.attributes)
	truncate(f.attributes, s.maxStringBytes)

	trace := traceOut{
		TraceID:      f.traceID,
		SpanID:       f.spanID,
		ParentSpanID: f.parentSpanID,
		Kind:         f.kind,
		Name:         truncateText(f.name, s.maxStringBytes),
		Method:       f.method,
		Path:         f.path,
		Status:       f.status,
		StartedAt:    unixSeconds(f.started),
		DurationMS:   milliseconds(time.Since(f.started)),
		Error:        truncateText(f.err, s.maxStringBytes),
		Attributes:   f.attributes,
	}

	spans := make([]spanOut, 0, len(f.spans))
	for _, span := range f.spans {
		status := "ok"
		if span.failed {
			status = "error"
		}
		truncate(span.attributes, s.maxStringBytes)
		spans = append(spans, spanOut{
			TraceID:      f.traceID,
			SpanID:       newSpanID(),
			ParentSpanID: f.spanID,
			Kind:         span.kind,
			Name:         truncateText(span.name, s.maxStringBytes),
			StartedAt:    unixSeconds(span.startedAt),
			DurationMS:   max(milliseconds(span.duration), 0),
			Status:       status,
			Location:     span.location,
			Attributes:   span.attributes,
		})
	}

	return &finished{trace: trace, spans: spans}
}

// unixSeconds is t as seconds since the Unix epoch, with a fraction.
func unixSeconds(t time.Time) float64 {
	return float64(t.UnixMicro()) / 1e6
}

func milliseconds(d time.Duration) float64 {
	return float64(d.Microseconds()) / 1000
}

// newTraceID is a W3C trace id: 32 hex digits, never all zeros.
func newTraceID() string {
	return randomHex(16)
}

// newSpanID is a W3C span id: 16 hex digits, never all zeros.
func newSpanID() string {
	return randomHex(8)
}

func randomHex(size int) string {
	id := make([]byte, size)
	for {
		_, _ = rand.Read(id)
		for _, b := range id {
			if b != 0 {
				return hex.EncodeToString(id)
			}
		}
	}
}

// parseTraceparent returns the trace id and span id of a traceparent
// (00-<trace id>-<span id>-<flags>).
func parseTraceparent(header string) (traceID, spanID string, ok bool) {
	parts := strings.Split(strings.ToLower(strings.TrimSpace(header)), "-")
	if len(parts) != 4 || !isHex(parts[0], 2) || !isHex(parts[1], 32) || !isHex(parts[2], 16) || !isHex(parts[3], 2) {
		return "", "", false
	}
	if strings.Trim(parts[1], "0") == "" || strings.Trim(parts[2], "0") == "" {
		return "", "", false
	}

	return parts[1], parts[2], true
}

func isHex(part string, size int) bool {
	if len(part) != size {
		return false
	}
	_, err := hex.DecodeString(part)

	return err == nil
}

// keeps reports whether a trace is kept when only rate of them are: the same choice as the
// server's WIRETAP_SAMPLE, so both keep the same traces.
func keeps(traceID string, rate float64) bool {
	if rate >= 1 {
		return true
	}
	if rate <= 0 || math.IsNaN(rate) {
		return false
	}

	return float64(hash(traceID))/float64(math.MaxUint64) < rate
}

// hash is FNV-1a, 64 bits, followed by a mix so close inputs spread over the whole range.
func hash(text string) uint64 {
	h := uint64(0xcbf29ce484222325)
	for i := 0; i < len(text); i++ {
		h ^= uint64(text[i])
		h *= 0x100000001b3
	}
	h ^= h >> 33
	h *= 0xff51afd7ed558ccd

	return h ^ (h >> 33)
}

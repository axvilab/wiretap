package wiretap

import (
	"fmt"
	"testing"

	"go.laravel.com/config"
)

func testSettings() settings {
	s := settingsFrom(config.NewEnv(map[string]string{"WIRETAP_ENABLED": "true"}))
	return s
}

func TestSpansPastTheLimitAreCountedButExceptionsKept(t *testing.T) {
	s := testSettings()
	s.maxEvents = 1
	f := newFrame(kindCommand, "import")
	f.record(newRecorded(spanQuery, "select 1"), s.maxEvents)
	f.record(newRecorded(spanQuery, "select 2"), s.maxEvents)
	f.record(newRecorded(spanException, "Boom"), s.maxEvents)

	done := f.finish(&s, newRedactor(s.maskFields))

	if len(done.spans) != 2 || done.spans[1].Kind != spanException {
		t.Fatalf("spans = %+v", done.spans)
	}
	if dropped := done.trace.Attributes["dropped_events"].(map[string]int); dropped[spanQuery] != 1 {
		t.Fatalf("dropped = %v", dropped)
	}
	if done.spans[0].ParentSpanID != done.trace.SpanID || done.spans[0].TraceID != done.trace.TraceID {
		t.Fatalf("span ids = %+v, trace = %+v", done.spans[0], done.trace)
	}
}

func TestAFrameIsSentOnce(t *testing.T) {
	s := testSettings()
	f := newFrame(kindJob, "SendMail")
	if f.finish(&s, newRedactor(nil)) == nil {
		t.Fatal("the first finish sent nothing")
	}
	if f.finish(&s, newRedactor(nil)) != nil {
		t.Fatal("the frame was sent twice")
	}
}

func TestSampledOutTracesAreNotSent(t *testing.T) {
	s := testSettings()
	s.sample = 0
	if newFrame(kindJob, "SendMail").finish(&s, newRedactor(nil)) != nil {
		t.Fatal("a sampled-out trace was sent")
	}
}

func TestAFrameContinuesATraceparent(t *testing.T) {
	f := newFrame(kindJob, "")
	f.continueFrom("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")

	if f.traceID != "4bf92f3577b34da6a3ce929d0e0e4736" || f.parentSpanID != "00f067aa0ba902b7" {
		t.Fatalf("frame = %s %s", f.traceID, f.parentSpanID)
	}
	for _, bad := range []string{"00-00000000000000000000000000000000-00f067aa0ba902b7-01", "garbage", ""} {
		if _, _, ok := parseTraceparent(bad); ok {
			t.Errorf("%q parsed", bad)
		}
	}
}

func TestIDsAreW3COnes(t *testing.T) {
	traceID, spanID := newTraceID(), newSpanID()
	if len(traceID) != 32 || len(spanID) != 16 {
		t.Fatalf("ids = %s %s", traceID, spanID)
	}
	if _, _, ok := parseTraceparent("00-" + traceID + "-" + spanID + "-01"); !ok {
		t.Fatal("own ids don't parse")
	}
}

func TestSamplingMatchesTheServer(t *testing.T) {
	kept := 0
	for n := range 100 {
		if keeps(fmt.Sprintf("%032x", n), 0.5) {
			kept++
		}
	}
	if kept < 30 || kept > 70 {
		t.Fatalf("kept %d of 100", kept)
	}
	if !keeps("anything", 1) || keeps("anything", 0) {
		t.Fatal("the edges are wrong")
	}
}

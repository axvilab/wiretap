package wiretap

import (
	"bytes"
	"compress/gzip"
	"encoding/json"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"
)

func finishedCommand(t *testing.T, name string) *finished {
	t.Helper()
	s := testSettings()
	f := newFrame(kindCommand, name)
	f.record(newRecorded(spanLog, strings.Repeat("x", 1000)), s.maxEvents)

	return f.finish(&s, newRedactor(nil))
}

func decode(t *testing.T, body []byte) map[string]any {
	t.Helper()
	r, err := gzip.NewReader(bytes.NewReader(body))
	if err != nil {
		t.Fatal(err)
	}
	raw, _ := io.ReadAll(r)
	var payload map[string]any
	if err := json.Unmarshal(raw, &payload); err != nil {
		t.Fatal(err)
	}

	return payload
}

func TestAFullBufferDropsTheOldestAndCountsIt(t *testing.T) {
	b := newBuffer(2)
	b.push(finishedCommand(t, "one"))
	b.push(finishedCommand(t, "two"))
	b.push(finishedCommand(t, "three"))

	batch := b.take()
	if b.droppedCount() != 1 || len(batch) != 2 || batch[0].trace.Name != "two" || batch[1].trace.Name != "three" {
		t.Fatalf("dropped %d, batch %v", b.droppedCount(), batch)
	}
}

func TestThePayloadIsFormatV2(t *testing.T) {
	var payload map[string]any
	if err := json.Unmarshal(encode("shop", []*finished{finishedCommand(t, "import")}), &payload); err != nil {
		t.Fatal(err)
	}

	trace := payload["traces"].([]any)[0].(map[string]any)
	span := payload["spans"].([]any)[0].(map[string]any)
	resource := payload["resource"].(map[string]any)
	if payload["v"] != 2.0 || resource["service"] != "shop" || resource["language"] != "go" {
		t.Fatalf("payload = %v", payload)
	}
	if trace["kind"] != "command" || span["kind"] != "log" || span["parent_span_id"] != trace["span_id"] {
		t.Fatalf("trace = %v, span = %v", trace, span)
	}
}

func TestLargeBatchesSplitAndATooLargeTraceLosesItsSpans(t *testing.T) {
	s := testSettings()
	s.maxPayloadBytes = 1500
	split := newSender(newBuffer(10), &s, "shop")
	if got := len(split.payloads([]*finished{finishedCommand(t, "a"), finishedCommand(t, "b")})); got != 2 {
		t.Fatalf("payloads = %d", got)
	}

	s.maxPayloadBytes = 600
	small := newSender(newBuffer(10), &s, "shop")
	payloads := small.payloads([]*finished{finishedCommand(t, "a")})
	payload := decode(t, payloads[0])
	trace := payload["traces"].([]any)[0].(map[string]any)
	if len(payload["spans"].([]any)) != 0 || !strings.HasPrefix(trace["attributes"].(map[string]any)["wiretap_error"].(string), "spans left out") {
		t.Fatalf("payload = %v", payload)
	}
}

func TestAFlushSendsWhatIsWaitingWithTheKey(t *testing.T) {
	var mu sync.Mutex
	var received []map[string]any
	var keys []string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body, _ := io.ReadAll(r.Body)
		mu.Lock()
		received = append(received, decode(t, body))
		keys = append(keys, r.Header.Get("X-Wiretap-Key"))
		mu.Unlock()
		w.WriteHeader(http.StatusAccepted)
	}))
	defer server.Close()

	s := testSettings()
	s.url, s.ingestKey = server.URL, "secret"
	b := newBuffer(10)
	sender := newSender(b, &s, "shop")
	go sender.run()
	b.push(finishedCommand(t, "one"))

	sender.flush(5 * time.Second)

	mu.Lock()
	defer mu.Unlock()
	if len(received) != 1 || keys[0] != "secret" || len(received[0]["traces"].([]any)) != 1 {
		t.Fatalf("received %v with keys %v", received, keys)
	}
}

func TestAFlushGivesUpAfterItsTimeout(t *testing.T) {
	s := testSettings()
	sender := newSender(newBuffer(10), &s, "shop")
	started := time.Now()

	sender.flush(50 * time.Millisecond)

	if time.Since(started) > time.Second {
		t.Fatal("the flush waited for a sender that doesn't run")
	}
}

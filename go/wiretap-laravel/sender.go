package wiretap

import (
	"bytes"
	"compress/gzip"
	"context"
	"encoding/json"
	"fmt"
	"log/slog"
	"net/http"
	"sync"
	"time"
)

const (
	// batchSize is the most traces in one payload.
	batchSize = 100
	// interval is how long a trace waits at most before its batch goes.
	interval = time.Second
	// warnEvery is how often a failure to send is logged at most.
	warnEvery = 5 * time.Minute
)

// buffer holds finished traces waiting to be sent. When it is full the oldest trace is dropped
// and counted, so a Wiretap that is down or slow never costs the app more than its memory.
type buffer struct {
	mu       sync.Mutex
	items    []*finished
	capacity int
	dropped  uint64
	// full wakes the sender when a batch is full.
	full chan struct{}
}

func newBuffer(capacity int) *buffer {
	return &buffer{capacity: max(capacity, 1), full: make(chan struct{}, 1)}
}

// push adds a finished trace, dropping the oldest when the buffer is full.
func (b *buffer) push(f *finished) {
	b.mu.Lock()
	defer b.mu.Unlock()
	if len(b.items) >= b.capacity {
		b.items[0] = nil
		b.items = b.items[1:]
		b.dropped++
	}
	b.items = append(b.items, f)
	if len(b.items) >= batchSize {
		select {
		case b.full <- struct{}{}:
		default:
		}
	}
}

// take removes and returns up to batchSize traces.
func (b *buffer) take() []*finished {
	b.mu.Lock()
	defer b.mu.Unlock()
	count := min(len(b.items), batchSize)
	batch := append([]*finished(nil), b.items[:count]...)
	b.items = b.items[count:]

	return batch
}

func (b *buffer) droppedCount() uint64 {
	b.mu.Lock()
	defer b.mu.Unlock()

	return b.dropped
}

// sender sends what the buffer collects from a goroutine of its own.
type sender struct {
	buffer          *buffer
	client          *http.Client
	url             string
	ingestKey       string
	maxPayloadBytes int
	service         string
	// flushes asks the goroutine to send everything now; it closes the channel it gets when done.
	flushes       chan chan struct{}
	warnedAt      time.Time
	reportedDrops uint64
}

func newSender(b *buffer, s *settings, service string) *sender {
	return &sender{
		buffer:          b,
		client:          &http.Client{Timeout: s.timeout},
		url:             s.url,
		ingestKey:       s.ingestKey,
		maxPayloadBytes: s.maxPayloadBytes,
		service:         service,
		flushes:         make(chan chan struct{}),
	}
}

// run sends batches at least once a second, when a batch is full, or when a flush asks.
func (s *sender) run() {
	ticker := time.NewTicker(interval)
	defer ticker.Stop()
	for {
		var done chan struct{}
		select {
		case <-ticker.C:
		case <-s.buffer.full:
		case done = <-s.flushes:
		}
		s.sendAll()
		if done != nil {
			close(done)
		}
	}
}

// flush waits until everything waiting is sent, or timeout passes.
func (s *sender) flush(timeout time.Duration) {
	timer := time.NewTimer(timeout)
	defer timer.Stop()
	done := make(chan struct{})
	select {
	case s.flushes <- done:
	case <-timer.C:
		return
	}
	select {
	case <-done:
	case <-timer.C:
	}
}

func (s *sender) sendAll() {
	for {
		batch := s.buffer.take()
		if len(batch) == 0 {
			break
		}
		for _, body := range s.payloads(batch) {
			if err := s.post(body); err != nil {
				s.warn(fmt.Sprintf("[Wiretap] can't reach the server at %s: %v", s.url, err))
			}
		}
	}
	if dropped := s.buffer.droppedCount(); dropped > s.reportedDrops {
		s.warn(fmt.Sprintf("[Wiretap] %d traces were dropped: the buffer was full", dropped-s.reportedDrops))
		s.reportedDrops = dropped
	}
}

// payloads returns the batch as gzipped v2 payloads, each at most maxPayloadBytes before gzip.
func (s *sender) payloads(batch []*finished) [][]byte {
	var payloads [][]byte
	pending := [][]*finished{batch}
	for len(pending) > 0 {
		part := pending[len(pending)-1]
		pending = pending[:len(pending)-1]
		body := encode(s.service, part)
		if len(body) <= s.maxPayloadBytes {
			payloads = append(payloads, gzipped(body))
			continue
		}
		if len(part) > 1 {
			half := len(part) / 2
			pending = append(pending, part[half:], part[:half])
			continue
		}
		// One trace too large: it goes without its spans, and says why.
		alone := *part[0]
		alone.spans = nil
		alone.trace.Attributes["wiretap_error"] = fmt.Sprintf("spans left out: %d bytes is over %d", len(body), s.maxPayloadBytes)
		payloads = append(payloads, gzipped(encode(s.service, []*finished{&alone})))
	}

	return payloads
}

func (s *sender) post(body []byte) error {
	request, err := http.NewRequestWithContext(context.Background(), http.MethodPost, s.url, bytes.NewReader(body))
	if err != nil {
		return err
	}
	request.Header.Set("Content-Type", "application/json")
	request.Header.Set("Content-Encoding", "gzip")
	if s.ingestKey != "" {
		request.Header.Set("X-Wiretap-Key", s.ingestKey)
	}
	response, err := s.client.Do(request)
	if err != nil {
		return err
	}
	_ = response.Body.Close()
	if response.StatusCode >= 400 {
		return fmt.Errorf("HTTP %d", response.StatusCode)
	}

	return nil
}

// warn logs message, at most once every five minutes.
func (s *sender) warn(message string) {
	if !s.warnedAt.IsZero() && time.Since(s.warnedAt) < warnEvery {
		return
	}
	s.warnedAt = time.Now()
	slog.Warn(message)
}

type payload struct {
	V        int        `json:"v"`
	Resource resource   `json:"resource"`
	Traces   []traceOut `json:"traces"`
	Spans    []spanOut  `json:"spans"`
}

type resource struct {
	Service  string `json:"service"`
	Language string `json:"language"`
}

// encode returns the batch as a format v2 body.
func encode(service string, batch []*finished) []byte {
	p := payload{V: 2, Resource: resource{Service: service, Language: "go"}, Traces: []traceOut{}, Spans: []spanOut{}}
	for _, f := range batch {
		p.Traces = append(p.Traces, f.trace)
		p.Spans = append(p.Spans, f.spans...)
	}
	body, err := json.Marshal(p)
	if err != nil {
		return nil
	}

	return body
}

func gzipped(body []byte) []byte {
	var out bytes.Buffer
	w := gzip.NewWriter(&out)
	_, _ = w.Write(body)
	_ = w.Close()

	return out.Bytes()
}

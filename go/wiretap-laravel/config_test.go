package wiretap

import (
	"slices"
	"testing"
	"time"

	"go.laravel.com/config"
)

func TestStarsStandForAnything(t *testing.T) {
	cases := []struct {
		pattern, value string
		want           bool
	}{
		{"*token*", "remember_token", true},
		{"*token*", "token", true},
		{"route:*", "route:list", true},
		{"a*b*c", "a-b-c", true},
		{"a*b*c", "a-c", false},
		{"cookie", "cookie", true},
		{"cookie", "set-cookie", false},
		{"ab*ba", "aba", false},
	}
	for _, c := range cases {
		if got := matches(c.pattern, c.value); got != c.want {
			t.Errorf("matches(%q, %q) = %v, want %v", c.pattern, c.value, got, c.want)
		}
	}
}

func TestEnvNamesMatchThePHPPackage(t *testing.T) {
	s := settingsFrom(config.NewEnv(map[string]string{
		"WIRETAP_ENABLED":     "true",
		"WIRETAP_URL":         "http://wiretap:9090/ingest",
		"WIRETAP_INGEST_KEY":  "key",
		"WIRETAP_SAMPLE":      "0.5",
		"WIRETAP_TIMEOUT_MS":  "500",
		"WIRETAP_BUFFER_SIZE": "10",
		"WIRETAP_MASK_FIELDS": "ssn, pin",
	}))

	if !s.enabled || s.url != "http://wiretap:9090/ingest" || s.ingestKey != "key" {
		t.Fatalf("settings = %+v", s)
	}
	if s.sample != 0.5 || s.timeout != 500*time.Millisecond || s.bufferSize != 10 {
		t.Fatalf("settings = %+v", s)
	}
	if !slices.Contains(s.maskFields, "*password*") || !slices.Equal(s.maskFields[len(s.maskFields)-2:], []string{"ssn", "pin"}) {
		t.Fatalf("mask fields = %v", s.maskFields)
	}
}

func TestOffUnlessEnabled(t *testing.T) {
	s := settingsFrom(config.NewEnv(map[string]string{}))
	if s.enabled || s.url != "http://localhost:9090/ingest" || s.sample != 1 || s.maxEvents != 2000 {
		t.Fatalf("defaults = %+v", s)
	}
}

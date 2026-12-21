package wiretap

import (
	"strconv"
	"strings"
	"time"

	"go.laravel.com/config"
)

// settings are Wiretap's settings, read from WIRETAP_* variables with the same names as the PHP
// package and the Laravel Rust crate.
type settings struct {
	// enabled is WIRETAP_ENABLED: nothing is recorded or sent unless it is true.
	enabled bool
	// url is WIRETAP_URL, Wiretap's ingest port.
	url string
	// ingestKey is WIRETAP_INGEST_KEY, sent as X-Wiretap-Key.
	ingestKey string
	// timeout is WIRETAP_TIMEOUT_MS: how long one send may take.
	timeout time.Duration
	// sample is WIRETAP_SAMPLE, the share of traces sent, chosen by trace id as the server does.
	sample float64
	// maxEvents is WIRETAP_MAX_EVENTS: spans kept per trace; more are only counted.
	maxEvents int
	// maxStringBytes is WIRETAP_MAX_STRING_BYTES: longer text is cut.
	maxStringBytes int
	// maxPayloadBytes is WIRETAP_MAX_PAYLOAD_BYTES: the largest payload, before gzip.
	maxPayloadBytes int
	// bufferSize is WIRETAP_BUFFER_SIZE: finished traces waiting to be sent.
	bufferSize int
	// maskFields are the keys whose values become *** before anything leaves the app.
	maskFields []string
	// ignorePaths are request paths, without the leading /, that are not recorded.
	ignorePaths []string
	// ignoreCommands are console commands that are not recorded.
	ignoreCommands []string
}

var defaultMaskFields = []string{
	"*password*",
	"*token*",
	"*secret*",
	"*api_key*",
	"*apikey*",
	"authorization",
	"proxy-authorization",
	"cookie",
	"set-cookie",
	"php-auth-pw",
	"*credit_card*",
	"*card_number*",
	"cvv",
	"cvc",
}

var defaultIgnoreCommands = []string{
	"schedule:run",
	"schedule:work",
	"queue:work",
	"queue:listen",
	"queue:restart",
	"list",
	"help",
	"env",
	"route:*",
	"config:*",
}

// settingsFrom reads the settings from env. An invalid number stops the application from
// starting, as the framework does for its own variables.
func settingsFrom(env *config.Env) settings {
	mask := append([]string{}, defaultMaskFields...)
	for _, field := range strings.Split(env.String("WIRETAP_MASK_FIELDS", ""), ",") {
		if field = strings.TrimSpace(field); field != "" {
			mask = append(mask, field)
		}
	}

	return settings{
		enabled:         env.Bool("WIRETAP_ENABLED", false),
		url:             env.String("WIRETAP_URL", "http://localhost:9090/ingest"),
		ingestKey:       env.String("WIRETAP_INGEST_KEY", ""),
		timeout:         time.Duration(max(env.Int("WIRETAP_TIMEOUT_MS", 2000), 1)) * time.Millisecond,
		sample:          env.Value("WIRETAP_SAMPLE", 1.0, parseFloat),
		maxEvents:       env.Int("WIRETAP_MAX_EVENTS", 2000),
		maxStringBytes:  env.Int("WIRETAP_MAX_STRING_BYTES", 65536),
		maxPayloadBytes: env.Int("WIRETAP_MAX_PAYLOAD_BYTES", 50*1024*1024),
		bufferSize:      max(env.Int("WIRETAP_BUFFER_SIZE", 1000), 1),
		maskFields:      mask,
		ignoreCommands:  append([]string{}, defaultIgnoreCommands...),
	}
}

func parseFloat(value string) (float64, error) {
	return strconv.ParseFloat(strings.TrimSpace(value), 64)
}

// matches reports whether value matches pattern, where * stands for any run of characters.
func matches(pattern, value string) bool {
	first, rest, wild := strings.Cut(pattern, "*")
	if !wild {
		return pattern == value
	}
	value, ok := strings.CutPrefix(value, first)
	if !ok {
		return false
	}

	parts := strings.Split(rest, "*")
	last := parts[len(parts)-1]
	for _, part := range parts[:len(parts)-1] {
		at := strings.Index(value, part)
		if at < 0 {
			return false
		}
		value = value[at+len(part):]
	}

	return len(value) >= len(last) && strings.HasSuffix(value, last)
}

func matchesAny(patterns []string, value string) bool {
	for _, pattern := range patterns {
		if matches(pattern, value) {
			return true
		}
	}

	return false
}

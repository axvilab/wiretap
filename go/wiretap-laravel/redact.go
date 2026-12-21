package wiretap

import (
	"fmt"
	"strings"
	"unicode/utf8"
)

// mask is what a secret value becomes.
const mask = "***"

// redactor masks the values of secret keys. A key is secret when it matches one of the patterns
// (*token*, authorization): * stands for anything, letters of any case match, and - and _ are
// the same, so *api_key* also covers the X-Api-Key header.
type redactor struct {
	patterns []string
}

func newRedactor(patterns []string) redactor {
	normalized := make([]string, len(patterns))
	for i, pattern := range patterns {
		normalized[i] = normalize(pattern)
	}

	return redactor{patterns: normalized}
}

func normalize(key string) string {
	return strings.ReplaceAll(strings.ToLower(key), "-", "_")
}

func (r redactor) sensitive(key string) bool {
	return matchesAny(r.patterns, normalize(key))
}

// redact masks every secret key's value in value, at any depth, in place.
func (r redactor) redact(value any) {
	switch value := value.(type) {
	case map[string]any:
		for key, inner := range value {
			if r.sensitive(key) {
				value[key] = mask
			} else {
				r.redact(inner)
			}
		}
	case []any:
		for _, inner := range value {
			r.redact(inner)
		}
	}
}

// query returns a query string, such as page=2&token=abc, with the values of secret keys masked.
func (r redactor) query(query string) string {
	pairs := strings.Split(query, "&")
	for i, pair := range pairs {
		if key, _, ok := strings.Cut(pair, "="); ok && r.sensitive(key) {
			pairs[i] = key + "=" + mask
		}
	}

	return strings.Join(pairs, "&")
}

// truncate cuts strings longer than max bytes, at any depth, with a note of how much went.
// Maps and lists are changed in place; the cut value is returned for a string.
func truncate(value any, max int) any {
	switch value := value.(type) {
	case string:
		return truncateText(value, max)
	case map[string]any:
		for key, inner := range value {
			value[key] = truncate(inner, max)
		}
	case []any:
		for i, inner := range value {
			value[i] = truncate(inner, max)
		}
	}

	return value
}

// truncateText cuts text to max bytes on a character boundary.
func truncateText(text string, max int) string {
	if len(text) <= max {
		return text
	}
	end := max
	for end > 0 && !utf8.RuneStart(text[end]) {
		end--
	}

	return text[:end] + fmt.Sprintf("… [%d more bytes]", len(text)-end)
}

package wiretap

import (
	"reflect"
	"strings"
	"testing"
)

func testRedactor() redactor {
	return newRedactor([]string{"*token*", "*api_key*", "authorization", "*password*"})
}

func TestSecretKeysAreMaskedAtAnyDepth(t *testing.T) {
	value := map[string]any{
		"Authorization": "Bearer abc",
		"X-Api-Key":     "k",
		"user":          map[string]any{"email": "a@example.com", "remember_token": "t"},
		"list":          []any{map[string]any{"password": "p"}},
	}

	testRedactor().redact(value)

	want := map[string]any{
		"Authorization": "***",
		"X-Api-Key":     "***",
		"user":          map[string]any{"email": "a@example.com", "remember_token": "***"},
		"list":          []any{map[string]any{"password": "***"}},
	}
	if !reflect.DeepEqual(value, want) {
		t.Fatalf("redacted = %v", value)
	}
}

func TestQueryValuesOfSecretKeysAreMasked(t *testing.T) {
	if got := testRedactor().query("page=2&api_token=abc&q"); got != "page=2&api_token=***&q" {
		t.Fatalf("query = %q", got)
	}
}

func TestLongTextIsCutOnACharacterBoundary(t *testing.T) {
	if got := truncateText(strings.Repeat("aé", 4), 4); got != "aéa… [8 more bytes]" {
		t.Fatalf("cut = %q", got)
	}
	nested := map[string]any{"list": []any{"abcdef"}}
	truncate(nested, 3)
	if nested["list"].([]any)[0] != "abc… [3 more bytes]" {
		t.Fatalf("nested = %v", nested)
	}
}

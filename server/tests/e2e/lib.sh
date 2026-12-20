# Helpers for the end-to-end checks: read Wiretap's API and fail with a message.
# WIRETAP_API (default http://127.0.0.1:8080/api) and WIRETAP_PASSWORD come from the caller.

API=${WIRETAP_API:-http://127.0.0.1:8080/api}

get() {
    curl -fsS -H "Authorization: Bearer ${WIRETAP_PASSWORD}" "$API$1"
}

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

pass() {
    echo "ok: $*"
}

# Waits up to 30 s for a trace the jq filter selects, and prints its trace id.
find_trace() {
    local filter=$1 id
    for _ in $(seq 1 60); do
        id=$(get "/traces?limit=500" | jq -r "[.[] | select($filter)][0].trace_id // empty")
        if [ -n "$id" ]; then
            echo "$id"
            return
        fi
        sleep 0.5
    done
    fail "no trace where $filter"
}

# Fails unless the jq expression is true for the JSON on stdin.
expect() {
    local json what=$2
    json=$(cat)
    if [ "$(jq -r "$1" <<<"$json")" != "true" ]; then
        echo "$json" | jq . >&2 || echo "$json" >&2
        fail "$what"
    fi
    pass "$what"
}

# Every node of a detail's tree, flattened.
NODES='[.tree[] | recurse(.children[])]'

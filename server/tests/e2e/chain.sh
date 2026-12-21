#!/usr/bin/env bash
# One request through three apps: the PHP test app's /api/chain calls the Laravel Rust test app's
# /api/chain, which calls the Laravel Go test app's /api/orders, which queues a job. Checked
# through the read API: one trace id holds all of it, each part under the one that called it.
set -euo pipefail
. "$(dirname "$0")/lib.sh"

id=$(find_trace '.kind == "request" and .name == "GET /api/chain" and .language == "php"')
echo "trace $id"

# Each app sends its part from a sender of its own: wait for the PHP and Rust requests, the Go
# request and the Go job
for _ in $(seq 1 60); do
    [ "$(get "/traces/$id" | jq '.traces | length')" -ge 4 ] && break
    sleep 0.5
done
trace=$(get "/traces/$id")
echo "$trace" | jq -c '[.traces[] | {language, service, kind, name, span_id, parent_span_id}]'

echo "$trace" | expect '[.traces[].language] | index("php") != null and index("rust") != null and index("go") != null' \
    "one trace id holds the PHP, Rust and Go apps"
echo "$trace" | expect '[.traces[] | .trace_id] | all(. == "'"$id"'")' "every part has the same trace id"
echo "$trace" | expect '(.tree | length) == 1 and .tree[0].type == "trace" and .tree[0].language == "php"
    and .tree[0].kind == "request" and .tree[0].parent_span_id == null' "the trace is one tree under the PHP request"

# PHP sends the span id of its outgoing call; Rust and Go send the span id of their request
PHP_CALL='.tree[0] | recurse(.children[]) | select(.type == "span" and .kind == "http")'
RUST="$NODES"' | map(select(.type == "trace" and .language == "rust" and .kind == "request"))[0]'
GO="$NODES"' | map(select(.type == "trace" and .language == "go" and .kind == "request"))[0]'
echo "$trace" | expect "[$PHP_CALL | .children[] | select(.type == \"trace\" and .language == \"rust\")] | length == 1" \
    "the Rust request is under the PHP app's outgoing call"
echo "$trace" | expect "($RUST) as \$rust | [$NODES[] | select(.type == \"trace\" and .language == \"go\" and .kind == \"request\"
    and .parent_span_id == \$rust.span_id)] | length == 1" "the Go request is under the Rust request"
echo "$trace" | expect "($RUST) | any(.children[]; .type == \"span\" and .kind == \"http\")" \
    "the Rust app's outgoing call is a span"
echo "$trace" | expect "($GO) as \$go | [$NODES[] | select(.type == \"trace\" and .kind == \"job\" and .language == \"go\"
    and .parent_span_id == \$go.span_id)] | length == 1" "the job the Go app queued is under the Go request"
echo "$trace" | expect "[$NODES[] | select(.kind == \"query\")] | length >= 3" "the queries of each app arrived"

get /status | expect '.ingest.dropped == 0 and .ingest.rejected == 0' "nothing was dropped or rejected"

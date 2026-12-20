#!/usr/bin/env bash
# What the PHP test app sent in format v2, checked through the read API: an N+1 page, a request and
# the jobs it queued as one trace, a sync job inside a request, the status of the response, masked
# secrets and an exception.
set -euo pipefail
. "$(dirname "$0")/lib.sh"

n_plus_one=$(find_trace '.path == "/api/posts-n-plus-one"')
get "/traces/$n_plus_one" | expect '.traces[0].n_plus_one and .traces[0].status == 200 and .traces[0].language == "php"' \
    "the N+1 page is flagged"
get "/traces/$n_plus_one" | expect "$NODES"' | map(select(.kind == "query" and .attributes.n_plus_one)) | length >= 5' \
    "each query of the loop is flagged"
get "/traces/$n_plus_one" | expect "$NODES"' | map(select(.type == "span")) | all(.parent_span_id != null)' \
    "spans hang under the request"
get "/traces/$n_plus_one" | expect '.trace_id | test("^[0-9a-f]{32}$")' "the trace id is a W3C one"

error=$(find_trace '.path == "/api/error"')
get "/traces/$error" | expect '.traces[0].status == 500 and (.traces[0].error | contains("Test exception"))' \
    "the exception page has status 500 and the error"
get "/traces/$error" | expect "$NODES"' | any(.kind == "exception" and .name == "RuntimeException")' \
    "the exception is a span"

teapot=$(find_trace '.path == "/api/teapot"')
get "/traces/$teapot" | expect '.traces[0].status == 418' "the status is the response's, not 200"

# The order page queues ProcessOrder, which queues UpdateInventory: all one trace.
order=$(find_trace '.path == "/api/orders" and .method == "POST"')
for _ in $(seq 1 60); do
    [ "$(get "/traces/$order" | jq '[.traces[] | select(.kind == "job")] | length')" -ge 2 ] && break
    sleep 0.5
done
get "/traces/$order" | expect '[.traces[] | select(.kind == "job") | .name] | sort == ["App\\Jobs\\ProcessOrder", "App\\Jobs\\UpdateInventory"]' \
    "the jobs the order queued are in the order's trace"
get "/traces/$order" | expect '(.tree | length) == 1 and .tree[0].kind == "request"' "the trace is one tree under the request"
get "/traces/$order" | expect "$NODES"' | (map(select(.type == "span" and .kind == "job")) | map(.span_id)) as $queued
    | map(select(.type == "trace" and .kind == "job")) | all(.parent_span_id as $p | $queued | index($p) != null)' \
    "each job hangs under the span that queued it"
get "/traces/$order" | expect "$NODES"' | any(.type == "trace" and .name == "App\\Jobs\\ProcessOrder"
    and any(.children[]; .kind == "query"))' "the job's queries are recorded under it"
get "/traces/$order" | expect '[.traces[] | select(.kind == "job") | .trace_id] | all(. == "'"$order"'")' \
    "the jobs share the request's trace id"

# A job run on the sync queue inside a request keeps the request's trace and what came after it.
sync=$(find_trace '.path == "/api/sync-job"')
get "/traces/$sync" | expect '[.traces[] | .kind] == ["request", "job"]' "the sync job is in the request's trace"
get "/traces/$sync" | expect '.tree[0].kind == "request" and ([.tree[0].children[] | select(.kind == "query") | .name]
    | any(contains("before the job")) and any(contains("after the job")))' \
    "the request keeps the queries from before and after the job"
get "/traces/$sync" | expect "$NODES"' | any(.type == "trace" and .kind == "job" and .name == "App\\Jobs\\UpdateInventory"
    and (.children | length) >= 3)' "the job's queries are under the job"

secrets=$(find_trace '.path == "/api/secrets"')
stored=$(get "/traces/$secrets")
for secret in e2e-bearer-token e2e-cookie e2e-api-key e2e-body-password e2e-body-token e2e-remember-token e2e-log-token '$2y$'; do
    if grep -qF -- "$secret" <<<"$stored"; then
        echo "$stored" | jq . >&2
        fail "the secret $secret was stored"
    fi
done
pass "no token, password or cookie was stored"
echo "$stored" | expect '.traces[0].attributes.request.headers.authorization == "***"
    and .traces[0].attributes.request.headers.cookie == "***"
    and .traces[0].attributes.request.body.password == "***"
    and .traces[0].attributes.request.body.email == "a@example.com"' "masked fields say so, the rest is kept"

get /status | expect '.ingest.dropped == 0 and .ingest.rejected == 0 and .ingest.written > 0' \
    "nothing was dropped or rejected"

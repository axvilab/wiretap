#!/usr/bin/env bash
# What the Laravel Go test app sent with the wiretap-laravel module, in format v2, checked through
# the read API: each kind the adapter records, the job that continues its request's trace, the
# outgoing call that carries it on, and masked secrets.
set -euo pipefail
. "$(dirname "$0")/../../server/tests/e2e/lib.sh"

orders=$(find_trace '.kind == "request" and .name == "GET /api/orders"')
get "/traces/$orders" | expect '.traces[0].service == "shop" and .traces[0].language == "go" and .traces[0].status == 200' \
    "the request came with its service, language and status"
get "/traces/$orders" | expect '.trace_id | test("^[0-9a-f]{32}$")' "the trace id is a W3C one"
get "/traces/$orders" | expect "$NODES"' | map(select(.kind == "query")) | length >= 6' "its queries arrived"
get "/traces/$orders" | expect '.traces[0].n_plus_one' "the loop of queries is flagged as N+1"
get "/traces/$orders" | expect "$NODES"' | any(.kind == "query" and (.location | test("^routes/api.go:[0-9]+$")))' \
    "a query says where the app made it"
get "/traces/$orders" | expect "$NODES"' | any(.kind == "cache" and .name == "orders:count")' "the cache calls arrived"
get "/traces/$orders" | expect "$NODES"' | any(.kind == "dump" and .name == "order count" and .attributes.value == "5")' \
    "the wiretap.Dump value arrived"
get "/traces/$orders" | expect "$NODES"' | any(.kind == "log" and .name == "Listed the orders"
    and .attributes.context.api_token == "***")' "the log line arrived with its secret masked"

for _ in $(seq 1 60); do
    [ "$(get "/traces/$orders" | jq '[.traces[] | select(.kind == "job")] | length')" -gt 0 ] && break
    sleep 0.5
done
get "/traces/$orders" | expect '.traces | any(.kind == "job" and .name == "app/jobs.ShipOrder")' \
    "the queued job continues the request's trace"
get "/traces/$orders" | expect '(.tree | length) == 1 and .tree[0].kind == "request"' "the trace is one tree under the request"
get "/traces/$orders" | expect "$NODES"' | any(.type == "trace" and .kind == "job"
    and any(.children[]; .kind == "query" and (.name | test("UPDATE orders"))))' "the job's query is under the job"

error=$(find_trace '.kind == "request" and .name == "GET /api/error"')
get "/traces/$error" | expect '.traces[0].status == 500 and (.traces[0].error | contains("Test exception"))' \
    "the failed request has status 500 and the error"
get "/traces/$error" | expect "$NODES"' | any(.kind == "exception" and .attributes.message == "Test exception"
    and (.location | test("^routes/api.go:")))' "the exception is a span with its place"

panicked=$(find_trace '.kind == "request" and .name == "GET /api/panic"')
get "/traces/$panicked" | expect "$NODES"' | any(.kind == "exception" and (.location | test("^routes/api.go:"))
    and any(.attributes.trace[]; .in_app and .function == "app/routes.panics"))' "a panic is an exception with its stack"

invalid=$(find_trace '.kind == "request" and .name == "POST /api/validate"')
get "/traces/$invalid" | expect '.traces[0].status == 422' "invalid input answers 422"
get "/traces/$invalid" | expect "$NODES"' | any(.kind == "validation" and .attributes.errors.total != null)' \
    "the field errors are a span"

outgoing=$(find_trace '.kind == "request" and .name == "GET /api/outgoing"')
get "/traces/$outgoing" | expect "$NODES"' | any(.kind == "http" and .attributes.status == 200
    and (.name | startswith("GET http://127.0.0.1:8000/api/ping")))' "the outgoing call is a span with its status"
get "/traces/$outgoing" | expect '.traces | any(.kind == "request" and .name == "GET /api/ping")' \
    "the service it called joins the trace"

mail=$(find_trace '.kind == "request" and .name == "POST /api/mail"')
get "/traces/$mail" | expect "$NODES"' | any(.kind == "mail" and .attributes.operation == "send" and .attributes.mailer == "log")' \
    "the mail sent is a span"

continued=$(find_trace '.trace_id == "4bf92f3577b34da6a3ce929d0e0e4736"')
get "/traces/$continued" | expect '.traces | any(.kind == "request" and .name == "GET /api/ping")' \
    "an incoming traceparent is continued"

secrets=$(find_trace '.kind == "request" and .name == "POST /api/secrets"')
stored=$(get "/traces/$secrets")
for secret in e2e-bearer-token e2e-cookie e2e-api-key e2e-query-token; do
    if grep -qF -- "$secret" <<<"$stored"; then
        echo "$stored" | jq . >&2
        fail "the secret $secret was stored"
    fi
done
pass "no token or cookie was stored"
echo "$stored" | expect '.traces[0].attributes.request.headers.authorization == "***"
    and .traces[0].attributes.request.headers.cookie == "***"
    and .traces[0].attributes.request.headers["x-api-key"] == "***"
    and (.traces[0].attributes.request.query | contains("page=2"))' "masked fields say so, the rest is kept"

report=$(find_trace '.kind == "command" and .name == "orders:report"')
get "/traces/$report" | expect '.traces[0].status == 0' "the command came with its exit code"
get "/traces/$report" | expect "$NODES"' | any(.kind == "query")' "the command's query arrived"
get "/traces/$report" | expect "$NODES"' | any(.kind == "log" and .name == "Orders report")' "the command's log line arrived"

task=$(find_trace '.kind == "schedule" and .name == "count orders"')
get "/traces/$task" | expect "$NODES"' | any(.kind == "query")' "the scheduled task's query arrived"

get /status | expect '.ingest.dropped == 0 and .ingest.rejected == 0' "nothing was dropped or rejected"

#!/usr/bin/env bash
# What the Laravel Rust test app sent over OpenTelemetry, checked through the read API: a request
# with its queries, and the queued job that continues its trace.
set -euo pipefail
. "$(dirname "$0")/lib.sh"

request=$(find_trace '.kind == "request" and .name == "GET /api/orders"')
get "/traces/$request" | expect '.traces[0].service == "shop" and .traces[0].language == "rust" and .traces[0].status == 200' \
    "the request came with its service and status"
get "/traces/$request" | expect "$NODES"' | map(select(.kind == "query")) | length >= 6' "its queries arrived"
get "/traces/$request" | expect '.traces[0].n_plus_one' "the loop of queries is flagged"

for _ in $(seq 1 60); do
    [ "$(get "/traces/$request" | jq '[.traces[] | select(.kind == "job")] | length')" -gt 0 ] && break
    sleep 0.5
done
get "/traces/$request" | expect '.traces | any(.kind == "job" and (.name | contains("ShipOrder")))' \
    "the queued job continues the request's trace"
get "/traces/$request" | expect "$NODES"' | any(.type == "trace" and .kind == "job" and .parent_span_id != null)' \
    "the job names the span that queued it"
get "/traces/$request" | expect "$NODES"' | any(.kind == "query" and (.name | test("UPDATE orders"; "i")))' \
    "the job's query arrived"

get /status | expect '.ingest.dropped == 0 and .ingest.rejected == 0' "nothing was dropped or rejected"

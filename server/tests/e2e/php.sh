#!/usr/bin/env bash
# What the PHP test app sent in format v1, checked through the read API: an N+1 page, a queued
# job and the job it queues in turn, and an exception.
set -euo pipefail
. "$(dirname "$0")/lib.sh"

n_plus_one=$(find_trace '.path == "/api/posts-n-plus-one"')
get "/traces/$n_plus_one" | expect '.traces[0].n_plus_one and .traces[0].status == 200' "the N+1 page is flagged"
get "/traces/$n_plus_one" | expect "$NODES"' | map(select(.kind == "query" and .attributes.n_plus_one)) | length >= 5' \
    "each query of the loop is flagged"
get "/traces/$n_plus_one" | expect "$NODES"' | map(select(.type == "span")) | all(.parent_span_id != null)' \
    "spans hang under the request"

error=$(find_trace '.path == "/api/error"')
get "/traces/$error" | expect '.traces[0].status == 500 and (.traces[0].error | contains("Test exception"))' \
    "the exception page has status 500 and the error"
get "/traces/$error" | expect "$NODES"' | any(.kind == "exception" and .name == "RuntimeException")' \
    "the exception is a span"

order=$(find_trace '.path == "/api/orders" and .method == "POST"')
get "/traces/$order" | expect "$NODES"' | any(.kind == "job" and .name == "App\\Jobs\\ProcessOrder" and .attributes.job_uuid != null)' \
    "the order page queued a job"
for _ in $(seq 1 60); do
    [ "$(get "/traces/$order" | jq '.jobs | length')" -gt 0 ] && break
    sleep 0.5
done
get "/traces/$order" | expect '.jobs[0].kind == "job" and .jobs[0].name == "App\\Jobs\\ProcessOrder"' \
    "the job's own trace is linked to the order"
job=$(get "/traces/$order" | jq -r '.jobs[0].trace_id')
get "/traces/$job" | expect ".queued_by == \"$order\"" "the job knows the trace that queued it"
get "/traces/$job" | expect "$NODES"' | any(.kind == "query")' "the job's queries are recorded"
for _ in $(seq 1 60); do
    [ "$(get "/traces/$job" | jq '.jobs | length')" -gt 0 ] && break
    sleep 0.5
done
get "/traces/$job" | expect '.jobs | any(.name == "App\\Jobs\\UpdateInventory")' "the job's own job is linked too"

get /status | expect '.ingest.dropped == 0 and .ingest.rejected == 0 and .ingest.written > 0' \
    "nothing was dropped or rejected"

#!/usr/bin/env bash
# Retrying a failed job from the web interface: sign in, open the failed job's trace, answer the
# question, and check the app retried it. The caller checks the app's failed jobs after.
# WIRETAP_WEB (default http://127.0.0.1:8080) and WIRETAP_PASSWORD come from the caller.
set -euo pipefail
. "$(dirname "$0")/lib.sh"

WEB=${WIRETAP_WEB:-http://127.0.0.1:8080}
JAR=$(mktemp)
trap 'rm -f "$JAR"' EXIT

token() {
    grep -o 'name="_token" value="[^"]*"' | head -1 | sed 's/.*value="//; s/"$//'
}

failed_job() {
    get "/traces?limit=500" | jq -r '[.[] | select(.kind == "job" and .name == "App\\Jobs\\ChargeCard"
        and .attributes.job_status == "failed")][0] // empty | "\(.trace_id) \(.span_id)"'
}
job=""
for _ in $(seq 1 60); do
    job=$(failed_job)
    [ -n "$job" ] && break
    sleep 0.5
done
[ -n "$job" ] || fail "no trace of the failed job"
read -r trace_id span_id <<<"$job"

login=$(curl -fsS -c "$JAR" -b "$JAR" "$WEB/admin/login")
curl -fsS -o /dev/null -c "$JAR" -b "$JAR" "$WEB/admin/login" \
    --data-urlencode "_token=$(token <<<"$login")" \
    --data-urlencode "email=admin@wiretap.local" \
    --data-urlencode "password=$WIRETAP_PASSWORD"

page="$WEB/admin/trace?id=$trace_id&span=$span_id"
curl -fsS -b "$JAR" "$page" | grep -q 'Retry…' || fail "the failed job offers no retry"
pass "the failed job offers a retry"

question=$(curl -fsS -c "$JAR" -b "$JAR" "$page&retry=$span_id")
grep -q 'queue:retry' <<<"$question" || fail "the retry asks no question"
pass "the retry asks first"

answer=$(curl -fsS -L -c "$JAR" -b "$JAR" "$page&retry=$span_id" \
    --data-urlencode "_token=$(token <<<"$question")" \
    --data-urlencode "_form=retry_job")
if ! grep -q 'back on the app' <<<"$answer"; then
    grep -o '"title":"[^"]*"[^}]*' <<<"$answer" >&2 || true
    fail "the app did not queue the job again"
fi
pass "the app put the job back on its queue"

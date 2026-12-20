#!/usr/bin/env bash
# Site monitoring in the running server: an uptime check of Wiretap's own health route, and a
# heartbeat sent to the ingest port.
set -euo pipefail
source "$(dirname "$0")/lib.sh"

INGEST=${WIRETAP_INGEST:-http://127.0.0.1:9090}

send() {
    curl -fsS -X "$1" -H "Authorization: Bearer ${WIRETAP_PASSWORD}" -H "Content-Type: application/json" \
        -H "Accept: application/json" "$API$2" ${3:+-d "$3"}
}

# The check runs inside the container, where Wiretap's web port is 127.0.0.1:8080.
site=$(send POST /sites '{"name": "Wiretap", "url": "http://127.0.0.1:8080/up", "uptime": true, "heartbeat": true}')
id=$(jq -r .id <<<"$site")
token=$(jq -r .heartbeat_token <<<"$site")

checked=
for _ in $(seq 1 40); do
    checked=$(get "/sites/$id/checks?kind=uptime" | jq -r '.[0].ok // empty')
    [ -n "$checked" ] && break
    sleep 0.5
done
[ "$checked" = "true" ] || fail "no passed uptime check within 20 s"
pass "the uptime check ran on its own and passed"
get "/sites/$id" | expect '.uptime["24h"] == 100 and ([.states[] | select(.kind == "uptime")][0].down == false)' \
    "the site shows its uptime and state"

curl -fsS "$INGEST/heartbeat/$token" >/dev/null || fail "the heartbeat was refused"
[ "$(curl -s -o /dev/null -w '%{http_code}' "$INGEST/heartbeat/unknown-token")" = "404" ] || fail "an unknown heartbeat was taken"
get "/sites/$id/checks?kind=heartbeat" | expect '.[0].ok == true and .[0].detail == "beat"' "the heartbeat is stored"

send DELETE "/sites/$id" >/dev/null
get /sites | expect 'length == 0' "the site is deleted"

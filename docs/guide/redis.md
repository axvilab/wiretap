---
title: Sending through Redis
summary: Let the PHP package push payloads to a Redis list that the Wiretap server reads, when the app can't reach the server directly.
order: 6
---

# Sending through Redis

With the `redis` driver the PHP package doesn't call the server: it appends each payload, gzipped, to a Redis list, and the server
takes them from it. Use it when the app reaches a Redis it shares with the server, but not the server's ingest port, or when a request
should never wait on the network to Wiretap.

In the app's `.env`:

```dotenv
WIRETAP_DRIVER=redis
# Optional: the connection of config/database.php and the list's name
WIRETAP_REDIS_CONNECTION=default
WIRETAP_REDIS_QUEUE=wiretap:events
```

On the server, the same Redis and the same list:

```bash
docker run -d --name wiretap \
  -p 8080:8080 -v wiretap:/data \
  -e WIRETAP_PASSWORD=change-me \
  -e WIRETAP_REDIS_URL=redis://:secret@redis.internal:6379/0 \
  -e WIRETAP_REDIS_QUEUE=wiretap:events \
  ghcr.io/axvilab/wiretap
```

`rediss://` connects over TLS. The list's name is used as it is: the app's Redis key prefix is left out on both sides.

## How it behaves

- The app pushes with `RPUSH` and keeps the list at `WIRETAP_REDIS_MAX_LENGTH` payloads (10,000 by default): while nobody reads it, the
  oldest go first, so the app's Redis doesn't fill up.
- The server takes them oldest first with `BLPOP`, one reader for the whole server. Each payload goes the way one sent to
  `POST /ingest` goes: format v1 or v2, at most 50 MB unzipped, `WIRETAP_SAMPLE` applied, held in memory and then on disk until it is
  written. One that can't be read lands in `rejected/` in `WIRETAP_SPOOL_PATH`, with the reason beside it.
- When Redis can't be reached, or the connection drops, the server logs it and tries again after 1 second, then 2, 4, up to 30 seconds
  between tries. The web interface and the other ports go on as before.
- Without `WIRETAP_REDIS_URL` the server reads no Redis.

The Rust and Go adapters send over HTTP only.

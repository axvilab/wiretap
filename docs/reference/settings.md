---
title: Settings
summary: Every environment variable of the Wiretap server and of its Laravel package.
order: 1
---

# Settings

## The server

| Variable | Default | What it does |
|---|---|---|
| `WIRETAP_PASSWORD` | none | the password of the pages; without it they are open |
| `WIRETAP_INGEST_KEY` | none | the key an application must send; without it anyone may send |
| `WIRETAP_RETENTION_DAYS` | `7` | how many days data is kept |
| `WIRETAP_STORAGE_PATH` | `/data/wiretap.duckdb` in the image | the file with the data |
| `WIRETAP_WEB_PORT` | `8080` | the pages |
| `WIRETAP_INGEST_PORT` | `9090` | takes data |
| `WIRETAP_SMTP_PORT` | `1025` | takes emails |
| `WIRETAP_APP_URL` | none | the application, to [retry failed jobs](../guide/replay.md) |
| `WIRETAP_REPLAY_SECRET` | none | the same secret as in the application |
| `WIRETAP_REDIS_ADDR` | none | reads from Redis too, such as `redis:6379` |
| `WIRETAP_REDIS_PASSWORD`, `WIRETAP_REDIS_DB` | none, `0` | for that Redis |
| `WIRETAP_REDIS_QUEUE` | `wiretap:events` | the list it reads |
| `WIRETAP_BATCH_SIZE`, `WIRETAP_FLUSH_MS` | `100`, `500` | how many events, or milliseconds, are written at once |

## The package

In the application's `.env`:

| Variable | Default | What it does |
|---|---|---|
| `WIRETAP_ENABLED` | `false` | turns it on |
| `WIRETAP_URL` | `http://localhost:9090/ingest` | the server |
| `WIRETAP_INGEST_KEY` | none | the server's key |
| `WIRETAP_DRIVER` | `http` | how data is sent: `http` or `redis` |
| `WIRETAP_FORMAT` | `2` | `2` sends traces and spans with W3C trace ids; `1` is for a server that reads only the older format |
| `WIRETAP_TIMEOUT_MS` | `50` | the longest it waits for the server, in milliseconds |
| `WIRETAP_MAX_PAYLOAD_BYTES` | `52428800` | a trace larger than this is sent without its events, saying so |
| `WIRETAP_MAX_EVENTS` | `2000` | events kept per request, job or command; past it they are only counted |
| `WIRETAP_MAX_STRING_BYTES` | `65536` | longer text is cut, with a marker saying how much |
| `WIRETAP_REDIS_CONNECTION` | `default` | the connection of `config/database.php` |
| `WIRETAP_REDIS_QUEUE` | `wiretap:events` | the list it appends to; read it from the front for the oldest first |
| `WIRETAP_REDIS_MAX_LENGTH` | `10000` | the most the list holds; past that the oldest are dropped |
| `WIRETAP_REPLAY_ENABLED` | on in `local` only | lets the server [retry a failed job](../guide/replay.md); `true` or `false` decides in any environment |
| `WIRETAP_REPLAY_SECRET` | none | the secret for that |

[What is collected](../guide/collecting.md) is in `config/wiretap.php`.

## Redis

With many requests, let the application write to Redis and the server read from there:

```env
WIRETAP_DRIVER=redis
```

and on the server `WIRETAP_REDIS_ADDR=redis:6379`. The application needs the extension `redis` or the package `predis/predis`.

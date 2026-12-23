---
title: Configuration
summary: Every environment variable of the Wiretap server and of its PHP, Rust and Go adapters.
order: 1
was: [reference/settings.md]
---

# Configuration

## The server

| Variable | Default | What it does |
|---|---|---|
| `WIRETAP_PASSWORD` | none | the password of `admin@wiretap.local` in the web interface, and of the [read API](read-api.md). Without it the web port listens on `127.0.0.1` only and the first start writes a made-up password to the log |
| `WIRETAP_INGEST_KEY` | none | the key the ingest and OTLP ports ask for, as `X-Wiretap-Key` or `Authorization: Bearer`. Without it they take data from anyone who reaches them |
| `APP_URL` | `http://localhost:8080` in the image | the address people open; other hosts get `400` |
| `WIRETAP_WEB_PORT` | `8080` | the web interface and the read API |
| `WIRETAP_INGEST_PORT` | `9090` | `POST /ingest` and the heartbeats |
| `WIRETAP_OTLP_PORT` | `4318` | `POST /v1/traces`, OpenTelemetry over HTTP |
| `WIRETAP_SMTP_PORT` | `1025` | the SMTP port that catches mail |
| `WIRETAP_INGEST_HOST` | `0.0.0.0` | the address the ingest, OTLP and SMTP ports listen on |
| `SERVER_HOST` | `0.0.0.0` with a password, `127.0.0.1` without | the address the web port listens on |
| `WIRETAP_RETENTION_DAYS` | `7` | days of data kept; `0` keeps everything |
| `WIRETAP_MAX_SIZE` | none | the most the data and mail files may take, such as `5GB` or `512MB`; the oldest goes first |
| `WIRETAP_SAMPLE` | `1` | the share of ordinary traces kept, from `0` to `1`, such as `0.2`; one that failed or was slow is always kept ([What is kept](../further/security.md#what-is-kept)) |
| `WIRETAP_MAIL_MAX_SIZE` | `25MB` | the largest message the SMTP port takes |
| `WIRETAP_MAIL_PATH` | `/data/mail` in the image | where caught mail keeps its raw message and attachments |
| `WIRETAP_SPOOL_PATH` | `/data/spool` in the image | where payloads wait on disk when memory is full; one that can't be read goes to `rejected/` there, with the reason beside it |
| `WIRETAP_REDIS_URL` | none | the Redis the PHP package's `redis` driver pushes to, such as `redis://:secret@redis:6379/0` or `rediss://` for TLS; without it the server reads no Redis ([Sending through Redis](../guide/redis.md)) |
| `WIRETAP_REDIS_QUEUE` | `wiretap:events` | the Redis list it reads, the app's `WIRETAP_REDIS_QUEUE` |
| `WIRETAP_REDIS_ADDR`, `WIRETAP_REDIS_PASSWORD`, `WIRETAP_REDIS_DB` | none | the 0.1 way to name the Redis, `host:port` with a password and a database; `WIRETAP_REDIS_URL` wins when both are set |
| `WIRETAP_APP_URL` | none | the PHP app's address, where the server asks it to retry a failed job ([Retrying a failed job](../guide/retry.md)) |
| `WIRETAP_REPLAY_SECRET` | none | the secret the app's `WIRETAP_REPLAY_SECRET` holds; retrying needs it and `WIRETAP_APP_URL` |
| `WIRETAP_KEY_PATH` | `/data/app.key` in the image | where the key of sign-in sessions is kept when `APP_KEY` isn't set |
| `APP_KEY` | made once and kept in `WIRETAP_KEY_PATH` | the key of sign-in sessions |
| `DUCKDB_PATH` | `/data/wiretap.duckdb` in the image | traces, spans, mail and checks |
| `DATABASE_URL` | `sqlite:///data/wiretap.sqlite?mode=rwc` in the image | users, sites, channels and alerts |
| `LOG_LEVEL` | Laravel Rust's | how much the server writes to its log |

DuckDB's own limits, such as `DUCKDB_MEMORY_LIMIT` and `DUCKDB_THREADS`, are read too: see
[laravel-duckdb](https://docs.rs/laravel-duckdb/latest/laravel_duckdb/struct.DuckDbConfig.html).

## PHP

In the application's `.env`:

| Variable | Default | What it does |
|---|---|---|
| `WIRETAP_ENABLED` | `false` | turns it on |
| `WIRETAP_URL` | `http://localhost:9090/ingest` | the server's ingest port |
| `WIRETAP_INGEST_KEY` | none | the server's ingest key |
| `WIRETAP_DRIVER` | `http` | how payloads leave: `http` to the server; `redis` appends them to a Redis list instead, which the server reads with `WIRETAP_REDIS_URL` ([Sending through Redis](../guide/redis.md)) |
| `WIRETAP_FORMAT` | `2` | `2` sends traces and spans with W3C trace ids; `1` is the format of the 0.1 package |
| `WIRETAP_TIMEOUT_MS` | `50` | the longest a send waits for the server, in milliseconds |
| `WIRETAP_MAX_EVENTS` | `2000` | events kept per request, job or command; past it they are only counted. The end, exceptions and jobs are always kept |
| `WIRETAP_MAX_STRING_BYTES` | `65536` | longer text (SQL, bodies, values) is cut, with a marker saying how much |
| `WIRETAP_MAX_PAYLOAD_BYTES` | `52428800` | a trace larger than this is sent without its events, saying so |
| `WIRETAP_MAIL_TRACE_HEADER` | `auto` | adds `X-Wiretap-Trace` to mail, so the SMTP port links it to its trace: `auto` when the mailer sends to that port, `always` or `never` |
| `WIRETAP_SMTP_HOST` | the host of `WIRETAP_URL` | the server's SMTP host, for `auto` |
| `WIRETAP_SMTP_PORT` | `1025` | the server's SMTP port, for `auto` |
| `WIRETAP_REDIS_CONNECTION` | `default` | the connection of `config/database.php`, for the `redis` driver |
| `WIRETAP_REDIS_QUEUE` | `wiretap:events` | the list it appends to |
| `WIRETAP_REDIS_MAX_LENGTH` | `10000` | the most the list holds; past that the oldest are dropped |
| `WIRETAP_REPLAY_ENABLED` | on in `local` only | registers `POST /_wiretap/retry-job`, which runs `queue:retry` for a failed job by its id, for the server's **Retry** ([Retrying a failed job](../guide/retry.md)); `true` or `false` decides in any environment |
| `WIRETAP_REPLAY_SECRET` | none | the secret that route asks for in `X-Wiretap-Secret`; `php artisan wiretap:replay-secret` writes one into `.env` |
| `TRACEPARENT` | none | an Artisan command started with it continues that trace |

What is collected, and the fields hidden, are in `config/wiretap.php`: [What the PHP package collects](../guide/collecting.md).

## Rust and Go

The same variables in both:

| Variable | Default | What it does |
|---|---|---|
| `WIRETAP_ENABLED` | `false` | nothing is recorded or sent unless `true` |
| `WIRETAP_URL` | `http://localhost:9090/ingest` | the server's ingest port |
| `WIRETAP_INGEST_KEY` | none | the server's ingest key, sent as `X-Wiretap-Key` |
| `WIRETAP_SAMPLE` | `1` | the share of traces sent, chosen by trace id as the server chooses; what failed is always sent |
| `WIRETAP_MASK_FIELDS` | none | more secret keys, separated by commas, on top of the defaults |
| `WIRETAP_TIMEOUT_MS` | `2000` | how long one send may take |
| `WIRETAP_MAX_EVENTS` | `2000` | spans kept per trace; more are counted |
| `WIRETAP_MAX_STRING_BYTES` | `65536` | longer text is cut, with a note of how much |
| `WIRETAP_MAX_PAYLOAD_BYTES` | `52428800` | the largest payload, before gzip |
| `WIRETAP_BUFFER_SIZE` | `1000` | finished traces waiting to be sent; when it is full the oldest is dropped |

The service name is `APP_NAME`; log lines are kept at the level of `LOG_LEVEL`. Paths and commands to leave out are set in code: see
the READMEs of the [Rust](https://github.com/axvilab/wiretap-laravel-rs#settings) and
[Go](https://github.com/axvilab/wiretap-laravel-go#settings) adapters.

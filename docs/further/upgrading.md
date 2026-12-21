---
title: Upgrading from 0.1
summary: Move a Wiretap 0.1 server and its PHP package to 0.2, and what changed for both.
order: 2
---

# Upgrading from 0.1

The 0.2 server is a new program under the same image name, `ghcr.io/axvilab/wiretap`. The PHP package has a new name.

## The PHP package

The package is now `axvilab/wiretap-laravel`; `axvi/wiretap-laravel` stays at 0.1.

```bash
composer remove axvi/wiretap-laravel
composer require axvilab/wiretap-laravel
```

The namespace is still `Axvi\Wiretap`, and a published `config/wiretap.php` keeps working. Publish it again to get the new parts,
`php artisan vendor:publish --tag=wiretap-config --force`, after saving your changes to it. What changed:

- **It sends format v2**: traces and spans with W3C trace ids. A 0.1 server can't read it; for one, set `WIRETAP_FORMAT=1`. The 0.2 server
  reads both, so a 0.1 package keeps working with it.
- **`Wiretap::$rid`, `$buffer`, `$startTime`, `$startMemory`, `flush()` and `flushAs()` are gone.** Code that read them uses
  `Wiretap::active()` (whether something is being recorded), `Wiretap::current()` (the open frame and its trace id),
  `Wiretap::events()` (what it recorded so far) and `Wiretap::finish()` (end it and send it).
- **Retrying a failed job is on in the `local` environment** without `WIRETAP_REPLAY_ENABLED`; elsewhere it still needs `true`, and
  `false` turns it off everywhere. A config published from 0.1 says `false`, so it stays off until you publish it again. `POST /_wiretap/retry-job` takes the job's `id` or `uuid`, checks `X-Wiretap-Secret` in constant time
  and takes 30 calls a minute.
- **`/_wiretap/dispatch-job`, `/_wiretap/replay-broadcast` and `/_wiretap/replay-command` are gone.** They ran what the caller sent.
- New settings: `WIRETAP_FORMAT`, `WIRETAP_MAX_EVENTS`, `WIRETAP_MAX_STRING_BYTES`, `WIRETAP_REDIS_MAX_LENGTH`,
  `WIRETAP_MAIL_TRACE_HEADER`, `WIRETAP_SMTP_HOST`, `WIRETAP_SMTP_PORT`: [Configuration](../reference/configuration.md#php).

## The server

**Start it on a new volume.** 0.2 keeps its data in other tables and runs as an unprivileged user, so it can't open a 0.1 volume. Traces,
mail, sites, channels and alert rules of 0.1 are not carried over: add the sites, channels and alerts again.

```bash
docker run -d --name wiretap \
  -p 8080:8080 -p 9090:9090 -p 4318:4318 -p 1025:1025 \
  -v wiretap-0.2:/data \
  -e WIRETAP_PASSWORD=change-me \
  ghcr.io/axvilab/wiretap
```

- **The web interface is at `/admin`.** Sign in as `admin@wiretap.local` with `WIRETAP_PASSWORD`. Without a password the web port
  listens on `127.0.0.1` only, so set one to reach it from outside the container.
- **The health check is `GET /up` on port 8080**, in place of `/health` on 9090.
- **The server answers only to `APP_URL`**: set it when you open Wiretap by another address than `http://localhost:8080`.
- **Port 4318 is new**: [OpenTelemetry](../guide/opentelemetry.md).
- **The server doesn't read Redis.** The PHP package's `redis` driver has nothing on the server to read it; use `http`.
- **The server doesn't call the application**: no replay from the web interface.
- **A health URL is no longer a check of its own**: watch it with an uptime check and a keyword.
- **Scheduled tasks are watched with heartbeats**: each site has a token the task calls ([Heartbeats](../guide/monitoring.md#heartbeats)).

Variables that are gone:

| Variable | Instead |
|---|---|
| `WIRETAP_STORAGE_PATH` | `DUCKDB_PATH`, `/data/wiretap.duckdb` in the image |
| `WIRETAP_BATCH_SIZE`, `WIRETAP_FLUSH_MS` | nothing: the server writes as data comes |
| `WIRETAP_CONFIG` | nothing: every setting is a variable |
| `WIRETAP_REDIS_ADDR`, `WIRETAP_REDIS_PASSWORD`, `WIRETAP_REDIS_DB`, `WIRETAP_REDIS_QUEUE` | nothing: send over HTTP |
| `WIRETAP_APP_URL`, `WIRETAP_REPLAY_SECRET` | nothing: the server doesn't call the application |

New: `WIRETAP_MAX_SIZE` caps the data, such as `5GB`; `WIRETAP_SAMPLE` keeps a share of traces, such as `0.2`; and
`WIRETAP_OTLP_PORT`, `WIRETAP_INGEST_HOST`, `WIRETAP_MAIL_MAX_SIZE`, `WIRETAP_MAIL_PATH`, `WIRETAP_SPOOL_PATH`, `WIRETAP_KEY_PATH`.
`WIRETAP_RETENTION_DAYS` deletes old data as it says. All of them: [Configuration](../reference/configuration.md#the-server).

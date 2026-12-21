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

- **The web interface is at the root of the web port, as in 0.1.** Sign in as `admin@wiretap.local` with `WIRETAP_PASSWORD`. Without a password the web port
  listens on `127.0.0.1` only, so set one to reach it from outside the container.
- **The health check is `GET /up` on port 8080**, in place of `/health` on 9090.
- **The server answers only to `APP_URL`**: set it when you open Wiretap by another address than `http://localhost:8080`.
- **Port 4318 is new**: [OpenTelemetry](../guide/opentelemetry.md).
- **Redis is read with the 0.1 variables or a URL.** `WIRETAP_REDIS_ADDR`, `WIRETAP_REDIS_PASSWORD`, `WIRETAP_REDIS_DB` and
  `WIRETAP_REDIS_QUEUE` still work; `WIRETAP_REDIS_URL`, such as `redis://:secret@redis:6379/0`, is the new way and wins when both are
  set. The server reads the list oldest first and reconnects by itself ([Sending through Redis](../guide/redis.md)).
- **Only failed jobs are retried from the web interface.** `WIRETAP_APP_URL` and `WIRETAP_REPLAY_SECRET` keep their meaning; a failed job
  of a PHP app has **Retry…** on its trace page ([Retrying a failed job](../guide/retry.md)). Replaying requests, broadcasts and
  commands is gone.
- **A health URL is no longer a check of its own**: watch it with an uptime check and a keyword.
- **Scheduled tasks are watched with heartbeats**: each site has a token the task calls ([Heartbeats](../guide/monitoring.md#heartbeats)).

Variables that are gone:

| Variable | Instead |
|---|---|
| `WIRETAP_STORAGE_PATH` | `DUCKDB_PATH`, `/data/wiretap.duckdb` in the image |
| `WIRETAP_BATCH_SIZE`, `WIRETAP_FLUSH_MS` | nothing: the server writes as data comes |
| `WIRETAP_CONFIG` | nothing: every setting is a variable |

New: `WIRETAP_MAX_SIZE` caps the data, such as `5GB`; `WIRETAP_SAMPLE` keeps a share of traces, such as `0.2`; `WIRETAP_REDIS_URL`; and
`WIRETAP_OTLP_PORT`, `WIRETAP_INGEST_HOST`, `WIRETAP_MAIL_MAX_SIZE`, `WIRETAP_MAIL_PATH`, `WIRETAP_SPOOL_PATH`, `WIRETAP_KEY_PATH`.
`WIRETAP_RETENTION_DAYS` deletes old data as it says. All of them: [Configuration](../reference/configuration.md#the-server).

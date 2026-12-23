# Changelog

The adapters have changelogs of their own: [PHP](https://github.com/axvilab/wiretap-laravel/blob/main/CHANGELOG.md),
[Rust](https://github.com/axvilab/wiretap-laravel-rs/blob/main/CHANGELOG.md), [Go](https://github.com/axvilab/wiretap-laravel-go/blob/main/CHANGELOG.md).

## 0.2.3 - 2026-12-23

### Server (`ghcr.io/axvilab/wiretap`)
- `WIRETAP_SAMPLE` leaves out ordinary traces only. One with an error, a slow request or query, or an N+1 loop is always kept, with all its
  parts. Before, the share applied to every trace, so `0.2` lost four errors in five. Traces are stored as they come and looked at after 10
  quiet minutes, so expect to see, and store, more of them than before.
- A loop over a masked column (`where email = ?`) is an N+1 loop again, not duplicates.

## 0.2.2 - 2026-12-22

- The PHP, Laravel Rust and Laravel Go adapters have repositories of their own. The Go module is now
  `github.com/axvilab/wiretap-laravel-go`.

### Server (`ghcr.io/axvilab/wiretap`)
- Runs on Laravel Rust 0.5 and Navis 0.12. A lost connection to the database is opened again, and a query outside a transaction is repeated once.

## 0.2.1 - 2026-12-22

### Server (`ghcr.io/axvilab/wiretap`)
- The lists read at a glance: a request's method and status, a job's attempt, a command's exit code and a site's check are badges in a
  colour of their state; routes with errors or N+1 loops, and exceptions first seen today, are marked.
- SQL in the list of queries is highlighted; paths, class names, commands, files and lines are in a fixed-width font.
- The mark shows in the folded sidebar and as the tab's icon, and the sidebar folds in one piece.

## 0.2.0 - 2026-12-22

A new server, written with Laravel Rust, and adapters for Laravel Rust and Laravel Go beside the PHP package.

### Server (`ghcr.io/axvilab/wiretap`)
- Traces from PHP, Rust and Go applications: Wiretap's format v1 and v2 on port 9090, OpenTelemetry over HTTP (protobuf or JSON) on
  port 4318.
- A web interface at the root of the web port: what went wrong over the last hour, day or week; lists of requests, jobs,
  commands and scheduled tasks, logs, exceptions grouped by class and message, and queries grouped by their shape, each with search,
  filters, tabs and totals; Performance with the slowest routes and jobs, the costliest queries and N+1 hot spots; a trace on a time
  line with N+1 loops, duplicate and slow queries marked; caught mail, sites, checks, channels and alerts. More users with
  `wiretap navis:user`.
- A read API under `/api` for traces, mail, sites, checks, channels and alerts.
- Mail caught on SMTP port 1025, with attachments and the raw `.eml`, linked to the trace that sent it.
- Site monitoring: uptime with an expected status and keyword, certificates, domains by RDAP, and heartbeats; alerts in Telegram, Slack
  and Microsoft Teams on changes only.
- `WIRETAP_RETENTION_DAYS` deletes old data; `WIRETAP_MAX_SIZE` caps the data; `WIRETAP_SAMPLE` keeps a share of traces.
- Payloads are taken at once and wait in memory, then on disk, until they are written.
- Reads the Redis list the PHP package's `redis` driver pushes to, with `WIRETAP_REDIS_URL` or the 0.1 `WIRETAP_REDIS_ADDR`,
  reconnecting by itself.
- Retries a failed job of a PHP app from its trace page or the list of failed jobs, after asking, through the app's `queue:retry`
  (`WIRETAP_APP_URL`, `WIRETAP_REPLAY_SECRET`).
- The image runs as an unprivileged user, has a health check at `GET /up`, and keeps everything in `/data`.

### PHP package (`axvilab/wiretap-laravel`)
- Format v2: traces and spans with W3C trace ids; a `traceparent` header, a queued job and a command started with `TRACEPARENT`
  continue their trace.
- Mail sent to Wiretap's SMTP port carries the trace id, so the caught mail is linked to its trace.
- `WIRETAP_MAX_EVENTS` and `WIRETAP_MAX_STRING_BYTES` bound what one trace keeps in memory; a trace over
  `WIRETAP_MAX_PAYLOAD_BYTES` is sent without its events, saying so.
- Secrets are masked at any depth, in outgoing calls and query values too.

### Laravel Rust adapter (`wiretap-laravel` crate), Laravel Go adapter (`github.com/axvilab/wiretap/go/wiretap-laravel`)
- Requests, queries with the place that ran them, transactions, exceptions, validation errors, jobs, commands, scheduled tasks, cache,
  outgoing HTTP, mail and logs, sent in format v2 from a background sender.
- `wiretap!(value)` and `wiretap.Dump(ctx, value)` to look at a value.
- `wiretap_laravel::http(client)` and `HTTP: wiretap.HTTP` send a `traceparent` header with outgoing requests, so the
  service called joins the trace.

### Breaking
- The PHP package is now `axvilab/wiretap-laravel` and replaces `axvi/wiretap-laravel`. The namespace `Axvi\Wiretap` is unchanged.
- The PHP package sends format v2 by default, which a 0.1 server can't read; `WIRETAP_FORMAT=1` sends the old format.
- `Wiretap::$rid`, `$buffer`, `$startTime`, `$startMemory`, `flush()` and `flushAs()` are gone; use `Wiretap::active()`,
  `current()`, `events()` and `finish()`.
- Retrying a failed job is on in the `local` environment without `WIRETAP_REPLAY_ENABLED`. `/_wiretap/dispatch-job`,
  `/_wiretap/replay-broadcast` and `/_wiretap/replay-command` are gone.
- The server needs a new volume: 0.1 data, sites, channels and alert rules are not carried over.
- The web interface is at the root of the web port, signed in as `admin@wiretap.local`; without `WIRETAP_PASSWORD` the web port listens on
  `127.0.0.1` only. The server answers only to the host of `APP_URL`.
- The health check is `GET /up` on port 8080, in place of `/health` on 9090.
- Replaying requests, broadcasts and commands from the web interface is gone; only failed jobs of PHP apps are retried.
- The health URL check is gone; heartbeats watch scheduled tasks.
- Removed server variables: `WIRETAP_STORAGE_PATH` (now `DUCKDB_PATH`), `WIRETAP_BATCH_SIZE`, `WIRETAP_FLUSH_MS`, `WIRETAP_CONFIG`.

See [Upgrading from 0.1](docs/further/upgrading.md).

## 0.1.2

No change in how it works.

- The documentation is in pages, in `docs/`, and the READMEs are short.
- The package's README names the right command, `php artisan wiretap:replay-secret`.

## 0.1.1

No code changes. A maintenance release so the published version and the repository agree again.

- `CONTRIBUTING.md` describes the project layout, the tech stack and how to work on it.
- The README links the author's books.

## 0.1.0

First public release. This is an early version: expect rough edges and breaking changes
before 1.0.

### Server (`ghcr.io/axvilab/wiretap`)
- One Docker image: ingest API, DuckDB storage, Vue UI, SMTP mail catcher, monitoring and notifications.
- Request traces with a tree of queries, jobs, cache, mail, HTTP client calls, logs and exceptions.
- N+1, duplicate and slow query detection.
- Replay of HTTP requests, jobs, broadcasts and commands, and retry of failed jobs.
- Performance pages: slowest endpoints and queries, response time trends, status codes.
- Site monitoring: uptime, SSL certificates, domain expiry, health URLs and scheduler heartbeats.
- Notifications to Telegram, Slack and Microsoft Teams.
- Password-protected UI and an optional ingest key.

### Laravel package (`axvi/wiretap-laravel`)
- Zero-config collector for Laravel 12 and 13 (PHP 8.2+), sent over HTTP or Redis with gzip.
- 18 listeners, each with its own switch, ignore list and data filter.
- `wiretap()` helper to send values to Wiretap without printing anything.
- Sensitive fields are masked before they leave the app.

### Fixed before release
- With `WIRETAP_PASSWORD` set, the UI itself was blocked, so the login form never loaded.
- `vendor:publish --tag=wiretap-config` did nothing until Wiretap was already enabled.

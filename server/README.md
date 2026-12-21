# Wiretap server on Laravel Rust

A Wiretap server written with [Laravel Rust](https://laravel.com/rust) and
[laravel-duckdb](https://crates.io/crates/laravel-duckdb). It takes traces from apps, stores them in
DuckDB, and shows them in a web interface built with [Navis](https://github.com/axvilab/navis-rs)
and through a read API.

## Ports

| Port | Variable | What |
| --- | --- | --- |
| 9090 | `WIRETAP_INGEST_PORT` | `POST /ingest`: Wiretap's format, v1 (the PHP package) and [v2](docs/ingest-v2.md); heartbeats, see [Monitoring](#monitoring) |
| 4318 | `WIRETAP_OTLP_PORT` | `POST /v1/traces`: OpenTelemetry over HTTP, protobuf or JSON |
| 1025 | `WIRETAP_SMTP_PORT` | SMTP: catches the mail apps send, see [Mail](#mail) |
| 8080 | `WIRETAP_WEB_PORT` | the web interface at `/admin`, and the read API |

The ingest ports answer at once and never wait for the database. Payloads wait in memory, then
on disk in `WIRETAP_SPOOL_PATH`, until they are written; one that can't be read goes to
`rejected/` there, with the reason in a `.reason` file beside it.

## Web interface

`http://localhost:8080/admin`. Sign in as `admin@wiretap.local` with `WIRETAP_PASSWORD`; the
server gives that user the password each time it starts. Without `WIRETAP_PASSWORD` the first
start makes a password up and writes it to the log once. More people get accounts of their own with
`wiretap navis:user`. Sign-in is limited to 5 tries a minute.

| Page | |
| --- | --- |
| What's wrong now | requests, errors and mails of the last 24 hours, and how many sites are up |
| Trace | a trace by its id: the request, its spans on a time line with N+1 loops, slow queries and duplicates marked, and the span picked with its SQL, its place in the code, its attributes and its exception |
| Mail | caught mail, newest first, searched by subject and recipient; a mail's headers, its HTML in a sandboxed frame with pictures from other sites off until asked for, its text, its attachments and the raw `.eml` |
| Sites, Channels, Alerts | the same sites, channels and alert rules as the API, written through the same checks; a site's page shows where each check stands and its uptime, a channel's has "Send a test" |
| Checks | every check of every site, newest first, filtered by site, check and result |

Secrets of channels show masked here too, and the edit form never fills them in: a box left empty
keeps the secret saved. Without `APP_KEY`, the key of the sign-in sessions is made once and kept in
`WIRETAP_KEY_PATH`.

## Read API

With `Authorization: Bearer <WIRETAP_PASSWORD>` when a password is set. Without a password, the
port listens on 127.0.0.1 only.

| Route | |
| --- | --- |
| `GET /api/traces?limit=50` | the newest traces, newest first, up to 500 |
| `GET /api/traces/{trace_id}` | the traces of that id, their spans as a tree, and linked jobs |
| `GET /api/mails?limit=50` | the newest mails, newest first, up to 500, without their bodies |
| `GET /api/mails/{id}` | a mail: from, to, cc, bcc, subject, headers, text and HTML, attachments |
| `GET /api/mails/{id}/attachments/{n}` | the `n`th attachment, from 0, as a download |
| `GET /api/mails/{id}/raw` | the message as it came, as an `.eml` file |
| `GET /api/sites`, `POST /api/sites` | the watched sites, and a new one, see [Monitoring](#monitoring) |
| `GET`, `PATCH`, `DELETE /api/sites/{id}` | a site with where each check stands and its uptime |
| `GET /api/sites/{id}/checks?kind=uptime&limit=100` | its newest checks, newest first, of one kind or all, up to 1000 |
| `GET /api/channels`, `POST /api/channels` | where alerts go: Telegram, Slack, Teams |
| `GET`, `PATCH`, `DELETE /api/channels/{id}` | a channel, its secrets masked |
| `POST /api/channels/{id}/test` | sends a test message; `502` with the reason when it fails |
| `GET /api/alerts`, `POST /api/alerts`, `DELETE /api/alerts/{id}` | which channel hears about which site and check |
| `GET /api/status` | payloads taken, written, rejected and dropped, and the size of the data and of the mail files |
| `GET /up` | health check, without a password |

## Settings

| Variable | Default | |
| --- | --- | --- |
| `APP_URL` | `http://localhost:8080` in the image | the address people open; other hosts get `400` |
| `WIRETAP_PASSWORD` | none | the read API's password, and that of `admin@wiretap.local` in the web interface |
| `WIRETAP_INGEST_KEY` | none | the key apps send as `X-Wiretap-Key` or `Authorization: Bearer` |
| `WIRETAP_RETENTION_DAYS` | `7` | days of data kept; `0` keeps everything |
| `WIRETAP_MAX_SIZE` | none | the most the data may take, such as `5GB`; the oldest goes first |
| `WIRETAP_SAMPLE` | `1` | the share of traces kept, from `0` to `1`; a trace is kept or dropped whole |
| `WIRETAP_SPOOL_PATH` | `/data/spool` in the image | where payloads wait on disk |
| `WIRETAP_KEY_PATH` | `/data/app.key` in the image | the key of the sign-in sessions, when `APP_KEY` isn't set |
| `WIRETAP_INGEST_HOST` | `0.0.0.0` | the address of the ingest ports and the SMTP port |
| `WIRETAP_MAIL_PATH` | `/data/mail` in the image | where caught mail keeps its files |
| `WIRETAP_MAIL_MAX_SIZE` | `25MB` | the largest message the SMTP port takes |

An app with OpenTelemetry, such as a Laravel Rust app with the `opentelemetry` feature, sends to
Wiretap with:

```ini
OTEL_EXPORTER_OTLP_ENDPOINT=http://wiretap:4318
OTEL_EXPORTER_OTLP_HEADERS=authorization=Bearer your-ingest-key
```

## Mail

Point an app's mailer at the SMTP port and every message stays in Wiretap; none is sent on.

```ini
MAIL_MAILER=smtp
MAIL_HOST=wiretap
MAIL_PORT=1025
```

The port speaks plain SMTP without TLS. `AUTH PLAIN` and `AUTH LOGIN` succeed with any name and
password, so mailer settings with credentials work as they are. It serves 50 connections at
once, takes up to 100 recipients a message, and closes a connection after a minute of silence or
ten minutes in all. It takes mail from anyone who reaches it, so keep it on a private network.

Each mail is a row in DuckDB with its sender, recipients, subject, headers, text and HTML; the
envelope recipients that no header names are its `bcc`. The raw message and each attachment are
files in `WIRETAP_MAIL_PATH/<id>/`, and the row lists the attachments' names, types and sizes.
Retention and `WIRETAP_MAX_SIZE` delete the files with the rows, and the size counts them.

A message with an `X-Wiretap-Trace: <trace id>` header is linked to that trace. The PHP package
adds it when the mailer sends to this port (`WIRETAP_MAIL_TRACE_HEADER`: `auto`, `always` or
`never`; `WIRETAP_SMTP_HOST` defaults to the host of `WIRETAP_URL`, `WIRETAP_SMTP_PORT` to 1025).
The SMTP port answers each message with `queued as <id>`, the mail's id; when an app's payload
reports that id for a mail it sent, the payload's copy is skipped.

Attachments download with `Content-Disposition: attachment` and `X-Content-Type-Options: nosniff`;
a type a browser could run, such as HTML or SVG, is sent as `application/octet-stream`.

## Monitoring

Wiretap watches sites and tells a Telegram chat, a Slack channel or a Teams channel when one
changes. A site may run four checks:

| Check | What it does | How often |
| --- | --- | --- |
| `uptime` | `GET` of the URL: the status (any `2xx` or `3xx`, or `expected_status`), and `keyword` in the first 1 MB of the page when set. Follows up to 5 redirects | every `interval_seconds` (60) |
| `certificate` | a TLS handshake with an `https` URL, verified as HTTP clients verify it; the expiry date is read even from an invalid certificate | every 6 hours, every `interval_seconds` while a failure waits to be confirmed |
| `domain` | the expiry of the registered domain (`example.co.uk` for `shop.example.co.uk`), by RDAP over HTTPS; a top-level domain without an RDAP server can't be checked | every 24 hours |
| `heartbeat` | a job calls `GET` or `POST :9090/heartbeat/{heartbeat_token}` each time it runs; no call within `heartbeat_interval_seconds` (3600) and `heartbeat_grace_seconds` (300) is a miss | as the calls come |

Each check is a row of `checks` in DuckDB, kept as long as the rest of the data. Channels hear
only about changes:

- down after `confirm_checks` (2) failed checks in a row, up again after as many passed ones,
  with how long it was down; a site that flaps between the two sends nothing;
- a missed heartbeat at once (the grace is its margin), and when the next one comes;
- a certificate that turns invalid, or valid again;
- a certificate that expires in 14, 7, 3 or 1 days, and a domain in 30, 14, 7 or 1 days or
  that has expired: once for each threshold, and once more when it was renewed.

The heartbeat goes to the ingest port, because the jobs that send it already reach that port,
while the web port may listen on 127.0.0.1 only. Its token is its key: it needs no ingest key.
Every new site gets a token of 32 characters.

```bash
# at the end of a backup script
curl -fsS http://wiretap:9090/heartbeat/<heartbeat_token>
```

A site:

```json
{"name": "Shop", "url": "https://shop.example.com/", "uptime": true, "certificate": true, "domain": true,
 "interval_seconds": 60, "timeout_seconds": 10, "expected_status": null, "keyword": null, "confirm_checks": 2,
 "heartbeat": false, "heartbeat_interval_seconds": 3600, "heartbeat_grace_seconds": 300}
```

Only `name` is required, and an update may send only the fields it changes. The uptime,
certificate and domain checks need a `url`, `http` or `https` only, without a user name or
password in it. Answers add `heartbeat_token`, `states` (where each check stands: `down`,
`checked_at`, `detail`, `expires_at`, `beat_at`, `down_since`) and `uptime`, the share of passed
uptime checks in percent over `24h`, `7d` and `30d` (`null` without checks; 30 days need
`WIRETAP_RETENTION_DAYS` of 30 or more). Turning a check off, or changing the URL, starts its
state over.

The URLs may point at private addresses, such as an app on the same Docker network: watching
internal sites is part of the job. Only someone with `WIRETAP_PASSWORD` can add them, and
without a password the API listens on 127.0.0.1 only.

A channel and an alert rule:

```json
{"name": "Team", "kind": "telegram", "token": "<bot token>", "chat_id": "-1001234567890"}
{"name": "Ops", "kind": "slack", "webhook_url": "https://hooks.slack.com/services/..."}
{"name": "Ops", "kind": "teams", "webhook_url": "https://....webhook.office.com/..."}

{"channel_id": 1, "site_id": null, "kind": null}
```

The bot token and the webhook URL are written, never read back: answers show the end of the
token and the host of the webhook, an update that leaves them out keeps them, and logs and
errors never carry them. An alert rule without `site_id` covers every site, without `kind`
every check. A channel without a rule hears nothing. Deleting a site or a channel deletes its
rules; deleting a site deletes its checks.

## Run it

```bash
docker build -t wiretap-rs server
docker run -d -p 8080:8080 -p 9090:9090 -p 4318:4318 -p 1025:1025 -v wiretap-rs:/data \
  -e WIRETAP_PASSWORD=secret -e WIRETAP_INGEST_KEY=key wiretap-rs
```

The data lives in `/data`: `wiretap.duckdb` for traces, mail and checks, `mail/` for the files of
caught mail, `wiretap.sqlite` for users, settings, sites, channels and alert rules, `app.key` for
the sign-in sessions.

## Develop

```bash
cp .env.example .env
cargo run -- migrate
cargo run
cargo test
```

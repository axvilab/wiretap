# Wiretap server on Laravel Rust

A Wiretap server written with [Laravel Rust](https://laravel.com/rust) and
[laravel-duckdb](https://crates.io/crates/laravel-duckdb). It takes traces from apps, stores them in
DuckDB, and serves them through a read API.

## Ports

| Port | Variable | What |
| --- | --- | --- |
| 9090 | `WIRETAP_INGEST_PORT` | `POST /ingest`: Wiretap's format, v1 (the PHP package) and [v2](docs/ingest-v2.md) |
| 4318 | `WIRETAP_OTLP_PORT` | `POST /v1/traces`: OpenTelemetry over HTTP, protobuf or JSON |
| 1025 | `WIRETAP_SMTP_PORT` | SMTP: catches the mail apps send, see [Mail](#mail) |
| 8080 | `WIRETAP_WEB_PORT` | the read API |

The ingest ports answer at once and never wait for the database. Payloads wait in memory, then
on disk in `WIRETAP_SPOOL_PATH`, until they are written; one that can't be read goes to
`rejected/` there, with the reason in a `.reason` file beside it.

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
| `GET /api/status` | payloads taken, written, rejected and dropped, and the size of the data and of the mail files |
| `GET /up` | health check, without a password |

## Settings

| Variable | Default | |
| --- | --- | --- |
| `APP_URL` | `http://localhost:8080` in the image | the address people open; other hosts get `400` |
| `WIRETAP_PASSWORD` | none | the read API's password |
| `WIRETAP_INGEST_KEY` | none | the key apps send as `X-Wiretap-Key` or `Authorization: Bearer` |
| `WIRETAP_RETENTION_DAYS` | `7` | days of data kept; `0` keeps everything |
| `WIRETAP_MAX_SIZE` | none | the most the data may take, such as `5GB`; the oldest goes first |
| `WIRETAP_SAMPLE` | `1` | the share of traces kept, from `0` to `1`; a trace is kept or dropped whole |
| `WIRETAP_SPOOL_PATH` | `/data/spool` in the image | where payloads wait on disk |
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

## Run it

```bash
docker build -t wiretap-rs server
docker run -d -p 8080:8080 -p 9090:9090 -p 4318:4318 -p 1025:1025 -v wiretap-rs:/data \
  -e WIRETAP_PASSWORD=secret -e WIRETAP_INGEST_KEY=key wiretap-rs
```

The data lives in `/data`: `wiretap.duckdb` for traces and mail, `mail/` for the files of caught
mail, `wiretap.sqlite` for users and settings.

## Develop

```bash
cp .env.example .env
cargo run -- migrate
cargo run
cargo test
```

# Wiretap server on Laravel Rust

A Wiretap server written with [Laravel Rust](https://laravel.com/rust) and
[laravel-duckdb](https://crates.io/crates/laravel-duckdb). It takes traces from apps, stores them in
DuckDB, and serves them through a read API.

## Ports

| Port | Variable | What |
| --- | --- | --- |
| 9090 | `WIRETAP_INGEST_PORT` | `POST /ingest`: Wiretap's format, v1 (the PHP package) and [v2](docs/ingest-v2.md) |
| 4318 | `WIRETAP_OTLP_PORT` | `POST /v1/traces`: OpenTelemetry over HTTP, protobuf or JSON |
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
| `GET /api/status` | payloads taken, written, rejected and dropped, and the size of the data |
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
| `WIRETAP_INGEST_HOST` | `0.0.0.0` | the address of the ingest ports |

An app with OpenTelemetry, such as a Laravel Rust app with the `opentelemetry` feature, sends to
Wiretap with:

```ini
OTEL_EXPORTER_OTLP_ENDPOINT=http://wiretap:4318
OTEL_EXPORTER_OTLP_HEADERS=authorization=Bearer your-ingest-key
```

## Run it

```bash
docker build -t wiretap-rs server
docker run -d -p 8080:8080 -p 9090:9090 -p 4318:4318 -v wiretap-rs:/data \
  -e WIRETAP_PASSWORD=secret -e WIRETAP_INGEST_KEY=key wiretap-rs
```

The data lives in `/data`: `wiretap.duckdb` for traces, `wiretap.sqlite` for users and settings.

## Develop

```bash
cp .env.example .env
cargo run -- migrate
cargo run
cargo test
```

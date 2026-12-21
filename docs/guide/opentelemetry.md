---
title: OpenTelemetry
summary: Send traces to Wiretap from any application with OpenTelemetry, over OTLP/HTTP on port 4318.
order: 5
---

# OpenTelemetry

Port 4318 takes OpenTelemetry traces over HTTP, `POST /v1/traces`, in protobuf (`application/x-protobuf`) or JSON
(`application/json`), gzipped or not. A Laravel Rust application with the framework's `opentelemetry` feature, or any other with an OTLP
exporter, sends with two lines:

```ini
OTEL_EXPORTER_OTLP_ENDPOINT=http://localhost:4318
OTEL_EXPORTER_OTLP_HEADERS=authorization=Bearer your-ingest-key
```

The second line is needed only when the server has `WIRETAP_INGEST_KEY`; the port takes the same key as the ingest port, as
`Authorization: Bearer` or `X-Wiretap-Key`.

## What becomes what

| Span | Becomes |
|---|---|
| a server span, or one with `http.route` and `http.request.method` | a request |
| a consumer span, or `messaging.operation.type` of `process` | a job |
| one with `process.exit.code` or `command` | a command |
| one with `task` | a scheduled task |
| a producer span | a queued job, inside its trace |
| `db.system.name` of `redis`, a name that starts with `cache.`, or `cache.key` | a cache call |
| `db.system.name`, `db.query.text` or `db.statement` | a query; `BEGIN`, `COMMIT`, `ROLLBACK`, `SAVEPOINT` and `RELEASE` are transactions |
| a client span with `http.request.method` | an outgoing HTTP call |
| a name that starts with `mail.` | a mail sent |
| span events named `exception` | an exception; other span events become log lines |

`service.name` of the resource is the service, `code.file.path` and `code.line.number` the place in the code. Spans of nothing Wiretap
shows, such as your own spans and background ticks, are left out, and so is a tree whose root is one of those.

Queries come without their values, so each query of an N+1 loop counts as different and a loop is still found
([Traces](traces.md#what-is-marked)); duplicates are not.

## OpenTelemetry or an adapter

The adapters for [PHP, Rust and Go](../start/adapters.md) record more than the framework's spans carry: log lines, validation errors,
values from `wiretap()`, and in PHP query values and whole mail. Use OpenTelemetry for an application that has it already, or one without
an adapter.

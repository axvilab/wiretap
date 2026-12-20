# Ingest format v2

`POST /ingest` on the ingest port (`WIRETAP_INGEST_PORT`, 9090) takes Wiretap's own JSON. A body
with `"v": 2` is format v2; a body without `v`, or with `"v": 1`, is format v1, the one the PHP
package 0.1 sends.

v2 carries traces and spans with their own ids, so one payload may hold parts of many traces,
and the parts of one trace may come in several payloads.

## The request

- `Content-Type: application/json`; `Content-Encoding: gzip` when the body is zipped.
- `X-Wiretap-Key: <key>` or `Authorization: Bearer <key>` when the server has `WIRETAP_INGEST_KEY`.
- At most 50 MB, zipped and unzipped.

The server answers `202 Accepted` as soon as it holds the body, before it reads it. `401` means
a wrong key, `413` a body too large, `400` a body that isn't gzip when it says so, or is empty.
A body that turns out not to be valid v2 is kept in the spool's `rejected/` directory with the
reason in a `.reason` file beside it.

## The body

```json
{
  "v": 2,
  "resource": {"service": "shop", "language": "php"},
  "traces": [
    {
      "trace_id": "4bf92f3577b34da6a3ce929d0e0e4736",
      "span_id": "00f067aa0ba902b7",
      "kind": "request",
      "name": "GET /orders/{order}",
      "method": "GET",
      "path": "/orders/42",
      "status": 200,
      "started_at": 1734700000.125,
      "duration_ms": 48.2,
      "user_id": "7",
      "attributes": {"route_name": "orders.show"}
    }
  ],
  "spans": [
    {
      "trace_id": "4bf92f3577b34da6a3ce929d0e0e4736",
      "span_id": "b9c7c989f97918e1",
      "parent_span_id": "00f067aa0ba902b7",
      "kind": "query",
      "name": "select * from orders where id = ?",
      "started_at": 1734700000.131,
      "duration_ms": 1.4,
      "location": "app/Http/Controllers/OrderController.php:31",
      "attributes": {"bindings": [42], "connection": "mysql"}
    }
  ],
  "mails": [
    {
      "trace_id": "4bf92f3577b34da6a3ce929d0e0e4736",
      "from": "shop@example.com",
      "to": ["customer@example.com"],
      "subject": "Your order",
      "html": "<p>Thanks!</p>",
      "text": "Thanks!",
      "attachments": [{"name": "invoice.pdf", "content_type": "application/pdf", "size": 18234}],
      "sent_at": 1734700000.160
    }
  ]
}
```

Every list may be left out. Times are Unix seconds with a fraction; durations are milliseconds.

### `resource`

| Field | |
| --- | --- |
| `service` | the app's name, such as `APP_NAME` |
| `language` | `php`, `rust` or `go` |

### `traces`: a request, job, command or scheduled task

| Field | Required | |
| --- | --- | --- |
| `trace_id` | yes | the trace it belongs to; W3C trace ids (32 hex digits) are best |
| `span_id` | yes | its own id; spans inside it name it as their parent |
| `parent_span_id` | | the span it continues, such as the span that queued a job |
| `kind` | yes | `request`, `job`, `command` or `schedule` |
| `name` | yes | the route, job class, command or task |
| `method`, `path` | | of a request |
| `status` | | the HTTP status of a request, the exit code of a command |
| `started_at` | yes | |
| `duration_ms` | | |
| `user_id` | | |
| `error` | | what went wrong, when it failed |
| `attributes` | | anything else, as a JSON object |

### `spans`: one thing inside a trace

| Field | Required | |
| --- | --- | --- |
| `trace_id`, `span_id` | yes | |
| `parent_span_id` | | the trace or span it sits in |
| `kind` | yes | `query`, `cache`, `http`, `mail`, `log`, `job`, `view`, `exception`, `dump`, `notification`, `auth`, `gate`, `transaction`, `model`, `broadcast` or `validation` |
| `name` | yes | the SQL of a query, the key of a cache call, `METHOD url` of an outgoing request, the class of an exception or queued job, the message of a log line |
| `started_at` | yes | |
| `duration_ms` | | |
| `status` | | `ok` (the default) or `error` |
| `location` | | `file:line` of the app code that made it, such as the caller of a query |
| `attributes` | | anything else; a query's values go in `bindings`, as a list |

### `mails`: an email the app sent

`from`, `to` and `cc` (lists), `subject`, `html`, `text`, `attachments` (name, content type and
size of each; not the content) and `sent_at`. `trace_id` links it to the trace that sent it.
`message_id` is the id the app's mailer reported for the message: when that is the id the SMTP
port answered with, the mail is already stored in full and this copy is skipped.

## What the server works out

- **Fingerprint**: a query's SQL with its values taken out (strings, numbers, `$1`, lists in
  `IN (...)`), so the same query with other values groups together.
- **N+1**: the same SELECT from the same `location`, with different `bindings`, 5 times or more
  in one trace. Spans get `"n_plus_one": true` in their attributes; the trace gets `n_plus_one`.
- **Duplicates**: the same SELECT with the same `bindings` again in one trace. Each repeat gets
  `"duplicate": true`; the trace counts them in `duplicate_queries`.
- **Slow queries**: 100 ms or longer. They get `"slow": true`; the trace counts them in
  `slow_queries`.

A query belongs to the trace it sits in by its parents, within the payload, so send a trace and
its queries in the same payload for the flags to count them.

## Sampling

With `WIRETAP_SAMPLE` below 1, the server keeps that share of trace ids and drops the rest
whole. The choice depends only on the trace id, so all payloads of one trace get the same one.

## Unknown values

An unknown `kind` or a missing id refuses the whole payload, with the reason in `rejected/`.
Unknown fields are ignored.

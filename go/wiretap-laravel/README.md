# Wiretap for Laravel Go

Sends what your [Laravel Go](https://github.com/laravel/go-framework) application does to
[Wiretap](https://github.com/axvilab/wiretap), a server of your own that shows it: requests with
their queries, jobs, commands, logs and errors.

## Installation

You need Laravel Go 0.4 and a
[running Wiretap server](https://github.com/axvilab/wiretap/blob/master/docs/start/installation.md).

```bash
go get github.com/axvilab/wiretap/go/wiretap-laravel
```

Add three lines to the options in `bootstrap/app.go`:

```go
import "github.com/axvilab/wiretap/go/wiretap-laravel"

func Options() laravel.Options {
	return laravel.Options{
		Packages:      []laravel.Package{wiretap.New()},
		QueryListener: wiretap.Queries,
		HTTP:          wiretap.HTTP,
		// ...
	}
}
```

and turn it on in `.env`:

```env
WIRETAP_ENABLED=true
WIRETAP_URL=http://localhost:9090/ingest
```

The package registers everything a package can. The query listener and the HTTP client hook can
only be set in the application's options, so they are the two other lines:

- `QueryListener: wiretap.Queries` records each query with its connection and the file and line
  that made it. Without it, queries still arrive, from the framework's `query` log line, without
  the connection.
- `HTTP: wiretap.HTTP` sends a `traceparent` header with each outgoing request, so a service you
  call that sends to Wiretap too joins the trace. If you already set `HTTP`, call it from yours:
  `return wiretap.HTTP(client).Timeout(10 * time.Second)`.

## Look at a value

```go
total := wiretap.Dump(r, order.Total, "order total")
user := wiretap.Dump(ctx, user)
```

The value appears in the trace of the request, job or command that the context belongs to, with
the file and line, and is returned as it was. Nothing is printed. The label is optional.

## Settings

| Variable | Default | |
|---|---|---|
| `WIRETAP_ENABLED` | `false` | nothing is recorded or sent unless true |
| `WIRETAP_URL` | `http://localhost:9090/ingest` | Wiretap's ingest port |
| `WIRETAP_INGEST_KEY` | | the server's ingest key, sent as `X-Wiretap-Key` |
| `WIRETAP_SAMPLE` | `1` | the share of traces sent, chosen by trace id as the server does |
| `WIRETAP_MASK_FIELDS` | | more secret keys, comma-separated, on top of the defaults |
| `WIRETAP_TIMEOUT_MS` | `2000` | how long one send may take |
| `WIRETAP_MAX_EVENTS` | `2000` | spans kept per trace; more are counted in `dropped_events` |
| `WIRETAP_MAX_STRING_BYTES` | `65536` | longer text is cut, with a note of how much |
| `WIRETAP_MAX_PAYLOAD_BYTES` | `52428800` | the largest payload, before gzip |
| `WIRETAP_BUFFER_SIZE` | `1000` | finished traces waiting to be sent |

The service name is `APP_NAME`. Log lines are kept at the level of `LOG_LEVEL`.

Request paths and commands to leave out go in the package value:

```go
Packages: []laravel.Package{&wiretap.Package{
	IgnorePaths:    []string{"health/*"},
	IgnoreCommands: []string{"inspire"},
}},
```

Values of secret keys become `***` before anything leaves the app: `*password*`, `*token*`,
`*secret*`, `*api_key*`, `*apikey*`, `authorization`, `proxy-authorization`, `cookie`,
`set-cookie`, `*credit_card*`, `*card_number*`, `cvv`, `cvc`, in headers, query strings and log
fields. Case and `-`/`_` don't matter, so `*api_key*` covers `X-Api-Key`.

## What is collected

| Kind | What is kept | From |
|---|---|---|
| requests | method, route, path, status, time, headers, query, client IP, request id | a global middleware |
| queries | SQL with placeholders, time, connection, the file and line that made it | `QueryListener`, or the `query` line |
| transactions | begin, commit, rollback, savepoints | `QueryListener` |
| N+1, duplicate and slow queries | flagged by the server from the above | |
| exceptions | type, message, place; the stack of a panic | `Errors.Report`, the framework's error line |
| validation | the field errors of invalid input | `Errors.Respond` |
| jobs | name, id, queue, connection, attempt, outcome, error; in the trace of the request that queued them | `JobProcessed`, the job's log entries |
| commands | name, exit code, time | the `command finished` line |
| scheduled tasks | name, expression, exit code, error | `TaskStarting`, `TaskFinished` |
| cache | key, operation, store, hit or miss | the `cache hit`, `missed`, `written`, `forgotten` lines |
| outgoing HTTP | method, address, status or error, time | the client's request line |
| mail | mailer, mailable, message id | the `mail sent` line |
| logs | message, level, package, fields, place | the log handler |
| `wiretap.Dump` | the value, label, file and line | |

Logs, queries and dumps join the trace through their context: log with the request's or job's
context (`slog.InfoContext(r, ...)`), as Laravel's own lines do.

A request that sends a `traceparent` header joins the caller's trace. A job queued by a request
joins the request's trace: the trace travels in the job's hidden context.

## How it sends

Each request, job, command or task is sent when it ends, in batches of format v2, gzipped, from a
goroutine of its own; a request never waits for Wiretap. Finished traces wait in a buffer of
`WIRETAP_BUFFER_SIZE`; when Wiretap is down or slow and the buffer fills, the oldest trace is
dropped and the count is logged as a warning, at most every five minutes. When a command ends,
`serve` and `queue:work --stop-when-empty` included, it waits up to two seconds for what is left,
so nothing is lost as the process exits.

## Not collected

Laravel Go 0.4 has no hook for these, so they are left out:

- **Query values and their types.** The query listener gets only the SQL with placeholders. The
  server tells an N+1 loop by repetition from the same place.
- **The stack of a returned error.** Go errors carry none; an exception has the place the
  framework logs for it. Panics keep their stack.
- **Mail content.** The framework logs only the mailer, mailable and id. To see whole mails, point
  the app's SMTP mailer at Wiretap's SMTP port (1025); they are stored there, without a link to
  the trace.
- **Rendered views.** The framework writes nothing when a view renders.
- **Queued jobs as spans in the request.** There is no event when a job is pushed; the job's trace
  hangs under the request instead.
- **The trace of a job queued from a command, a task or another job.** A job queued by a job
  joins the trace of the request that started the chain; one queued by a command starts its own.
- **Notifications, sign-ins, gates and policies, model events, broadcasts.**
- **Request and response bodies, the signed-in user, command arguments,** and the headers and
  bodies of outgoing calls.
- **Replay** of requests, jobs and commands.

## License

MIT. See [LICENSE](../../LICENSE).

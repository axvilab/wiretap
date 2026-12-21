---
title: Traces
summary: Read everything one request, job, command or scheduled task did, with N+1 loops, duplicate and slow queries marked.
order: 1
---

# Traces

A trace is one request, job, command or scheduled task and everything it did while it ran: queries, cache calls, outgoing HTTP calls,
mail, queued jobs, views, logs, dumps and exceptions, each with its time.

![A request on the time line, its N+1 loop marked, and the query picked with its SQL and attributes](../screenshots/trace.png)

## Open a trace

The **Trace** page opens a trace by its id. The id is in:

- a caught mail's page, as **Sent by**, which links to the trace that sent it;
- the read API: `GET /api/traces` lists the newest traces, `GET /api/traces/{trace_id}` gives one ([read API](../reference/read-api.md));
- the `traceparent` header your application or its caller sends, which carries the trace id.

## The time line

Each row is a span on a time line, nested under the span that made it. A job queued by a request is drawn under it with the spans of its
own run, and **Linked** lists the jobs it queued, the mail it sent and the trace that queued it.

![A request that queued two jobs: their queries, the mail one sent, and a duplicate query picked](../screenshots/trace-jobs.png)

Pick a row to see it on the right: a query's SQL, the file and line that ran it and its attributes; an exception's class, message and
stack.

## What is marked

| Mark | When |
|---|---|
| **N+1 ×n** | the same `SELECT` from the same place ran 5 or more times with different values; the rows are drawn as one, and a warning above the time line says which query to load at once |
| **duplicate** | the same `SELECT` with the same values ran again in the trace |
| **slow** | a query took 100 ms or more |
| **Error** | the trace ended with an error; its message is shown above the time line |

Queries are compared with their values taken out, so `where id = 1` and `where id = 2` are the same query.

## How long data is kept

Seven days, or `WIRETAP_RETENTION_DAYS`, and no more than `WIRETAP_MAX_SIZE` when that is set: the oldest goes first.
See [Configuration](../reference/configuration.md#the-server).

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

A trace's page is at `/traces/{trace_id}`. The lists under **Activity** lead to it:

| List | What it shows | Tabs |
|---|---|---|
| **Requests** | method, path, status, how long it took, the user, the app, and a flag: **Error**, **N+1**, **Slow queries** or **Duplicate queries** | Errors (5xx), Slow (1 s or more) |
| **Jobs** | each attempt: the job, its result, attempt, time, queue and error; **Retry…** on a failed job of a PHP app ([Retrying failed jobs](retry.md)) | Failed |
| **Commands** | artisan commands and scheduled tasks, their exit code and error | Failed |
| **Logs** | each line logged inside a trace, its level and where it came from | Warnings and errors |

Each list searches as you type, filters by its columns, sorts and pages; the search of Requests finds a trace id too. **Exceptions**
counts each error once by its class and message and opens the latest trace that had it, and **Queries**, under Performance, does the
same for each query by its shape and opens its slowest run.

![Requests, newest first, with the N+1 loops and errors flagged](../screenshots/requests.png)

The page of a mail caught from a PHP app links to the trace that sent it as **Sent by**, and the read API gives traces too: `GET /api/traces` lists the
newest, `GET /api/traces/{trace_id}` gives one ([read API](../reference/read-api.md)).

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

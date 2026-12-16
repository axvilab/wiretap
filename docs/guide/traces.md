---
title: Traces
summary: Read everything one request, job or command did, with repeated and slow queries marked.
order: 1
---

# Traces

Each request, job, command and scheduled task is a trace: all that happened while it ran, in order, with the time.

![A request with its queries and views, and a warning about a repeated query](images/trace.webp)

A trace has the queries, the cache, the jobs it started, the emails, calls to other services, the views and the errors. So the question "what
does this page really do" has one place to look.

## Warnings

| Warning | When |
|---|---|
| N+1 | the same query with other values again and again, as in a loop |
| duplicate query | the same query with the same values more than once |
| slow query | longer than 100 ms |
| slow request | longer than a second |

They show in the list too. The last two limits are yours to change on the Settings page.

## Find the slow ones

**Performance** has the ten slowest addresses and the ten slowest queries, and leads from each to a trace. **Dashboard** shows requests, errors and times
for the last minute or up to seven days.

## The pages

| Page | What is there |
|---|---|
| Activity | everything, as it happens |
| Requests, Commands, Schedule, Jobs | one kind, with filters |
| Exceptions | traces that ended badly |
| Mail, Notifications, Broadcasts, Logs | what was sent and written |
| Monitoring | [your sites](monitoring.md) |
| Settings | limits, how long data is kept, how much there is |

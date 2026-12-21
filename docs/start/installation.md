---
title: Run the server
summary: Run the Wiretap server with one docker run line and sign in to it.
order: 1
---

# Run the server

You need Docker.

```bash
docker run -d --name wiretap \
  -p 8080:8080 -p 9090:9090 -p 4318:4318 -p 1025:1025 \
  -v wiretap:/data \
  -e WIRETAP_PASSWORD=change-me \
  ghcr.io/axvilab/wiretap
```

| Port | What it is for |
|---|---|
| 8080 | the web interface, and the [read API](../reference/read-api.md) |
| 9090 | `POST /ingest`: what the [adapters](adapters.md) send; heartbeats of [watched sites](../guide/monitoring.md#heartbeats) |
| 4318 | `POST /v1/traces`: [OpenTelemetry](../guide/opentelemetry.md) over HTTP |
| 1025 | SMTP: [catches mail](../guide/mail.md) |

Everything is kept in the `/data` volume. The image checks itself at `GET /up` on port 8080, so `docker ps` shows it `healthy` once it has
started.

## Sign in

Open <http://localhost:8080> and sign in as `admin@wiretap.local` with the password of `WIRETAP_PASSWORD`. The server gives that user the
password each time it starts, so changing the variable and restarting changes the password.

Without `WIRETAP_PASSWORD`:

- the web port listens on `127.0.0.1` inside the container only, so `-p 8080:8080` doesn't reach it;
- the first start makes a password up and writes it to the log once: `docker logs wiretap`.

More people get accounts of their own with:

```bash
docker exec -it wiretap wiretap navis:user
```

## The address

The server answers only to the address in `APP_URL`, `http://localhost:8080` in the image; other hosts get `400 Bad Request`. When you
open it by another name or port, say so:

```bash
-e APP_URL=https://wiretap.example.com
```

## What you see

| Page | |
|---|---|
| What's wrong now | requests, errors and jobs of the last hour, day or week on a chart, the errors seen, the sites that are down, the jobs that failed and the N+1 loops |
| Exceptions | errors counted once by their class and message, with the latest trace that had each |
| Performance | the time of requests on a chart, routes and jobs by their median, p95 and slowest run against the period before, the queries that cost most, N+1 hot spots; **Queries** lists every query by its shape |
| Requests, Jobs, Commands, Logs | everything the apps did, newest first, to search, filter and open: see [Traces](../guide/traces.md) |
| Mail | caught mail, newest first: see [Mail](../guide/mail.md) |
| Sites, Checks, Channels, Alerts | see [Watching sites](../guide/monitoring.md) |

![What's wrong now: requests and errors over the last 24 hours, the errors seen and the sites that are down](../screenshots/home.png)

![Performance: the time of requests on a chart, the costliest queries and the N+1 hot spots](../screenshots/performance.png)

The pages that look back over time choose the period with **1h**, **24h** and **7d**; the choice is in the address, `?period=7d`.
The panel's pages before 0.2 were under `/admin`; those addresses lead to the same pages.

Next: [connect an application](adapters.md). Before others can reach the server, read [Security](../further/security.md).

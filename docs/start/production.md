---
title: On a real server
summary: Protect a Wiretap server with a password and keys, and choose what to collect and keep.
order: 2
---

# On a real server

Wiretap holds requests, queries and emails of your users. Without settings anyone who reaches its ports can read them, so set these first:

```yaml
services:
  wiretap:
    image: ghcr.io/axvilab/wiretap
    restart: unless-stopped
    ports:
      - "127.0.0.1:8080:8080"
    volumes:
      - wiretap_data:/data
    environment:
      WIRETAP_PASSWORD: ${WIRETAP_PASSWORD}
      WIRETAP_INGEST_KEY: ${WIRETAP_INGEST_KEY}
      WIRETAP_RETENTION_DAYS: 7

volumes:
  wiretap_data:
```

- **`WIRETAP_PASSWORD`** asks for a password on the pages.
- **`WIRETAP_INGEST_KEY`** refuses data without the key. Put the same key in the application's `.env`.
- **Ports.** Here the pages are open only on the machine itself, for a reverse proxy with HTTPS in front. Port 9090 isn't open at all: an application in
  the same Docker network reaches it by name. Leave out 1025 unless you catch emails.

## What is kept

Seven days, or as many as `WIRETAP_RETENTION_DAYS` says. Older data is deleted.

Passwords, tokens, cookies and card numbers are [masked](../guide/collecting.md#hide-secrets) before they leave the application. Look over that list and add fields
of your own.

## What it costs the application

The package sends a request's data after the response has gone to the browser (under PHP-FPM), packed with gzip, over a connection it keeps
open, and waits at most `WIRETAP_TIMEOUT_MS` (50 ms) for the server. A job or a command waits that long when it ends. A long command keeps at
most `WIRETAP_MAX_EVENTS` events in memory. With many requests use
[Redis](../reference/settings.md#redis), and leave out [what you don't look at](../guide/collecting.md).

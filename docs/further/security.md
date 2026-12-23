---
title: Security
summary: Protect a Wiretap server with a password and an ingest key, and keep its other ports private.
order: 1
was: [start/production.md]
---

# Security

Wiretap holds requests, queries, mail and logs of your users. Set these before anyone else can reach it.

```yaml
services:
  wiretap:
    image: ghcr.io/axvilab/wiretap
    restart: unless-stopped
    ports:
      - "127.0.0.1:8080:8080"
    volumes:
      - wiretap:/data
    environment:
      APP_URL: https://wiretap.example.com
      WIRETAP_PASSWORD: ${WIRETAP_PASSWORD}
      WIRETAP_INGEST_KEY: ${WIRETAP_INGEST_KEY}

volumes:
  wiretap:
```

## The password

`WIRETAP_PASSWORD` is the password of `admin@wiretap.local` and of the [read API](../reference/read-api.md). Without it the web port
listens on `127.0.0.1` only, and the first start writes a made-up password to the log. Too many sign-in attempts from one address are
refused for a while. Give other people accounts of their own with `wiretap navis:user` instead of sharing the password.

The server answers only to the host of `APP_URL`; put HTTPS in front of it with a reverse proxy.

## The ingest key

Without `WIRETAP_INGEST_KEY` the ingest port (9090) and the OTLP port (4318) take data from anyone who reaches them. With it, they answer
`401` to a request without the key in `X-Wiretap-Key` or `Authorization: Bearer`. Put the same key in each application's
`WIRETAP_INGEST_KEY`, or in `OTEL_EXPORTER_OTLP_HEADERS` for OpenTelemetry.

## Heartbeat tokens

`/heartbeat/{token}` on the ingest port needs no ingest key: the token is the key. Anyone with a site's token can report its job as run, so
keep tokens out of public code. To change a token, delete the site and add it again.

## Ports

- **8080**: behind the reverse proxy, as above.
- **9090 and 4318**: only for your applications. An application on the same Docker network reaches them by name, without publishing them
  at all.
- **1025**: the SMTP port takes mail from anyone who reaches it, with any password, and never sends it on. Keep it on a private
  network, and leave it out when you don't catch mail.

## What leaves the application

The adapters replace the values of secret fields with `***` before anything is sent: passwords, tokens, secrets, API keys, cookies,
`Authorization` headers and card numbers, at any depth. Look over the list and add the names that are private in your application: in
PHP `mask_fields` in [the config](../guide/collecting.md#hide-secrets), in Rust and Go `WIRETAP_MASK_FIELDS`. Text that isn't split
into fields, such as a dump or the body of a mail, is sent as it is.

The adapters also take the values out of the text of database errors, and mask query values by the column they belong to: PHP sends all
values, Rust those bound with `bind_visible`, Go none. Names, addresses and phone numbers are not on the list: add `*email*`, `*phone*`
and the like when your users' data must stay in the application. To send no query values at all from PHP, set `'bindings' => 'none'` for
[queries](../guide/collecting.md#queries-without-values).

## Caught mail

A mail's HTML is shown in a sandboxed frame without scripts or forms, and pictures from other sites stay off until asked for.
Attachments download as files, and a type a browser could run is sent as `application/octet-stream`.

## Channel secrets

Bot tokens and webhook URLs of alert channels are written, never read back: pages and the API show only their end or host, and logs and
errors never carry them.

## What is kept

Seven days, or `WIRETAP_RETENTION_DAYS`, and no more than `WIRETAP_MAX_SIZE`. In production, `WIRETAP_SAMPLE=0.2` on the server
keeps one ordinary trace in five.

A trace that needs a look is kept whatever the share, with all its parts:

- something in it failed: an exception, an error in the log, a `5xx` answer, a failed job, a command that ended with an error;
- a request took a second or more, or a query 100 ms or more;
- it has an N+1 loop.

Every trace is stored as it comes, and shown. The server looks at it once it has been quiet for 10 minutes, so a job that fails a few
minutes after its request keeps the request too. A part that comes later than that is kept or left out on its own.

The Rust and Go adapters read the same variable, to send less. An adapter knows only its own part of a trace: it always sends a request,
job or command that failed, but not the slow ones and N+1 loops, nor the parts of other apps. To keep those, set the share on the server only.

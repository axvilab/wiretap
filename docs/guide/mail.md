---
title: Mail
summary: Catch the mail your application sends on Wiretap's SMTP port, or keep a copy of what the PHP package sees sent.
order: 3
---

# Mail

## Catch it

Point the application's mailer at port 1025. Every message stays in Wiretap; none is sent on.

```env
MAIL_MAILER=smtp
MAIL_HOST=localhost
MAIL_PORT=1025
```

This works for any application, in any language. The port speaks plain SMTP without TLS; `AUTH PLAIN` and `AUTH LOGIN` succeed with any
name and password, so mailer settings with credentials work as they are. It takes messages up to `WIRETAP_MAIL_MAX_SIZE` (25 MB) and up
to 100 recipients each, serves 50 connections at once, and closes a connection after a minute of silence or ten minutes in all.

It takes mail from anyone who reaches it: keep port 1025 on a private network ([Security](../further/security.md#ports)).

## Keep a copy

The PHP package sends each mail the application sends, whatever the mailer: Postmark, SES or SMTP. The mail goes out as always, and
Wiretap keeps who it went to, the subject, the HTML and the text, linked to the request or job that sent it. To keep none, turn `mail` off
in [the package's config](collecting.md).

When the PHP application sends to Wiretap's SMTP port, it adds an `X-Wiretap-Trace` header, so the caught mail is linked to its trace, and
the copy from the package is skipped: the mail appears once. `WIRETAP_MAIL_TRACE_HEADER` sets when the header is added:
[Configuration](../reference/configuration.md#php).

The Rust and Go adapters record that a mail was sent, as a span in the trace, without its content. To see their mail whole, catch it on
the SMTP port.

## Read it

**Mail** lists caught mail, newest first, searched by subject and recipient.

![The list of caught mail](../screenshots/mails.png)

A mail's page shows its sender, recipients, `cc` and `bcc` (the envelope recipients no header names), the trace that sent it (for a PHP
app), the HTML,
the text, the attachments and the raw `.eml` to download.

![A caught mail: its headers, the trace that sent it, and its HTML](../screenshots/mail.png)

The HTML is shown in a sandboxed frame: no scripts, no forms. Pictures from other sites stay off until you press **Show pictures**.
Attachments download as files; a type a browser could run, such as HTML or SVG, is sent as `application/octet-stream`.

## Where it is kept

Each mail is a row in DuckDB; the raw message and each attachment are files in `WIRETAP_MAIL_PATH` (`/data/mail` in the image). Retention
and `WIRETAP_MAX_SIZE` delete the files with the rows.

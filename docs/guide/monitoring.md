---
title: Watching sites
summary: Check that sites answer, certificates and domains are valid and jobs run, and get alerts in Telegram, Slack or Microsoft Teams.
order: 4
was: [guide/alerts.md]
---

# Watching sites

Add a site on the **Sites** page. It doesn't have to be a Laravel one, nor send anything to Wiretap.

![The list of watched sites and their checks](../screenshots/sites.png)

## Checks

| Check | What it does | How often |
|---|---|---|
| Uptime | `GET` of the URL: any `2xx` or `3xx` status, or the expected status you set, and a keyword in the first 1 MB of the page when you set one. Follows up to 5 redirects | every 60 seconds, or as you set |
| Certificate | a TLS handshake with an `https` URL, verified as HTTP clients verify it; the expiry date is read even from an invalid certificate | every 6 hours |
| Domain | the expiry of the registered domain (`example.co.uk` for `shop.example.co.uk`), by RDAP; a top-level domain without an RDAP server can't be checked | every 24 hours |
| Heartbeat | your job calls Wiretap each time it runs; no call in time is a miss | as the calls come |

A site's page shows where each check stands and its uptime over 24 hours, 7 and 30 days (30 days need `WIRETAP_RETENTION_DAYS` of 30
or more). **Checks** lists every check of every site, newest first, filtered by site, check and result.

The URLs may point at private addresses, such as an application on the same Docker network: watching internal sites is part of the job.

## Heartbeats

Every site gets a heartbeat token of 32 characters, shown on its page as **Ping**. A job calls the ingest port with it each time it runs:

```bash
# at the end of a backup script
curl -fsS http://wiretap:9090/heartbeat/<heartbeat_token>
```

`GET` and `POST` both work. A miss is no call within the interval (3600 seconds) and the grace (300 seconds) you set. The token is the key:
the call needs no ingest key, so treat the token as a secret.

## Alerts

Add a **Channel**: a Telegram chat (a bot token and a chat id), a Slack channel or a Microsoft Teams channel (an incoming webhook URL).
**Send a test** on its page sends a message there. Then add **Alerts**: which channel hears about which site and which check. An alert
without a site covers every site, without a check every check. A channel without an alert hears nothing.

Channels hear only about changes:

- a site down after 2 failed checks in a row (or as many as you set), and up again after as many passed ones, with how long it was down;
  a site that flaps between the two sends nothing;
- a missed heartbeat at once, and when the next one comes;
- a certificate that turns invalid, or valid again;
- a certificate that expires in 14, 7, 3 or 1 days, and a domain in 30, 14, 7 or 1 days or that has expired: once for each threshold,
  and once more when it was renewed.

The bot token and the webhook URL are written, never read back: pages and the API show the end of the token and the host of the webhook,
and a form left empty keeps the saved one.

Sites, channels and alerts can also be managed through the [read API](../reference/read-api.md).

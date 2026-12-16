---
title: Watching your sites
summary: Check that sites answer, certificates and domains are paid for and scheduled tasks run.
order: 6
---

# Watching your sites

Add a site on the **Monitoring** page. It doesn't have to be a Laravel one.

| What | How often | When it warns |
|---|---|---|
| the site answers | as often as you set, from 5 seconds | it doesn't |
| the certificate | every hour | 14 days before its end, or as you set |
| the domain | every day | 30 days before its end |
| a health address | every 30 seconds | |

A site behind a login can be checked with a token, a name and a password, headers of your own or a parameter in the address.

A health address may answer in the format of [Spatie's Health](https://spatie.be/docs/laravel-health) or in plain JSON. The page then shows each check.

## Scheduled tasks

Name a command and say how often it must run, or at what time of day. Wiretap sees the runs through the package and warns when one is missing. It begins after
the first run it has seen.

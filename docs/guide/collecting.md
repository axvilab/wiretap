---
title: What is collected
summary: Choose which events Wiretap collects, leave out the noise and hide private fields.
order: 5
---

# What is collected

```bash
php artisan vendor:publish --tag=wiretap-config
```

makes `config/wiretap.php`, with a part for each kind of event.

## Turn a kind off

```php
'cache' => [
    'enabled' => false,
],
```

| Kind | What is kept |
|---|---|
| `requests` | method, address, status, time, headers, body |
| `queries` | SQL, values, time |
| `exceptions` | class, message, place, the stack |
| `jobs` | class, queue, status, data |
| `mail` | to, from, subject, text, attachments |
| `cache` | key, hit or miss, writes |
| `notifications` | channel, class, who to |
| `http_client` | calls to other services and their answers |
| `auth` | sign-ins, sign-outs, failed attempts |
| `commands`, `schedule` | what ran and how it ended |
| `gate` | what was asked and the answer |
| `dumps`, `validation`, `transactions`, `logs` | as their names say |
| `models` | created, updated, deleted |
| `views`, `broadcasts` | name and data |

## Leave some out

`ignore` takes names with `*`:

```php
'queries' => [
    'enabled' => true,
    'ignore' => ['select * from sessions*'],
],
```

It is the address for a request, the SQL for a query and the class for a job.

## Keep less of each

`body`, `payload`, `data` and `context` say how much is kept:

| Value | What is kept |
|---|---|
| `'all'` | everything |
| `'keys'` | the names of the fields, without values |
| `['user', 'order']` | only these |
| `'none'` | nothing |

```php
'views' => [
    'enabled' => true,
    'ignore' => ['errors.*'],
    'data' => 'none',
    'overrides' => [
        'emails.*' => ['user', 'order'],
    ],
],
```

## Hide fields

```php
'mask_fields' => [
    'password',
    'password_confirmation',
    'token',
    'secret',
    'credit_card',
],
```

Their values become `***` before they leave the application, at any depth and in any case of letters. Add what is private in yours.

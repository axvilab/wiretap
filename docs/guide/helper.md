---
title: Look at a value
summary: Send a value from your code to its trace in Wiretap without printing anything, in PHP, Rust or Go.
order: 2
---

# Look at a value

Like `dump()`, but the page stays as it was. The value appears in the trace of the request, job or command it ran in, with the file and
the line, and is given back as it was, so it fits anywhere.

## PHP

```php
wiretap($order);
wiretap($order->total, 'order total');

return wiretap($query->get(), 'results')->map(fn ($row) => $row->name);
```

`dump()` and `dd()` are in the trace as well, with the file and the line.

## Rust

```rust
use wiretap_laravel::wiretap;

let total = wiretap!(order.total, "order total");
let user = wiretap!(User::find(1).await?);
```

Anything with `Debug` can be sent.

## Go

```go
total := wiretap.Dump(r, order.Total, "order total")
user := wiretap.Dump(ctx, user)
```

The first argument is the request's or job's context, which tells the value's trace. The label is optional.

That makes it useful where output breaks things: in an API, a queued job or a command that other programs read.

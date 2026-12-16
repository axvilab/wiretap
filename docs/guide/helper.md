---
title: The wiretap() helper
summary: Look at a value from your code in Wiretap without changing what the page shows.
order: 2
---

# The wiretap() helper

Like `dump()`, but the page stays as it was. The value appears in the trace:

```php
wiretap($order);
wiretap($order->total, 'order total');
```

It gives the value back, so it fits anywhere:

```php
$user = wiretap(User::find(1), 'found user');

return wiretap($query->get(), 'results')->map(fn ($row) => $row->name);
```

That makes it useful where output breaks things: in an API, a queued job or a Livewire component.

`dump()` and `dd()` are in the trace as well, with the file and the line.

package commands

import (
	"context"
	"log/slog"

	laravel "go.laravel.com"
	"go.laravel.com/console"
	"go.laravel.com/db"
	"go.laravel.com/schedule"
)

var All = []laravel.Command{&Report{}}

// Report counts the orders that haven't shipped yet.
type Report struct{}

func (*Report) Name() string        { return "orders:report" }
func (*Report) Description() string { return "Count the orders that haven't shipped yet" }

func (*Report) Run(ctx context.Context, c *console.Console) error {
	waiting, err := db.SelectOne[int64](ctx, "SELECT COUNT(*) FROM orders WHERE shipped = 0")
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "Orders report", "waiting", waiting)
	c.Linef("%d orders wait to ship", waiting)

	return nil
}

func Schedule(ctx context.Context, s *schedule.Schedule) {
	s.Call("count orders", countOrders).EveryMinute()
}

func countOrders(ctx context.Context) error {
	total, err := db.SelectOne[int64](ctx, "SELECT COUNT(*) FROM orders")
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "Counted the orders", "total", total)

	return nil
}

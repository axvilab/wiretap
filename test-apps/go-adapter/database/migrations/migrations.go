package migrations

import (
	"context"

	"go.laravel.com/db"
	"go.laravel.com/queue"
	"go.laravel.com/schema"
)

var All = []db.Migration{
	{Name: "2026_12_21_000000_create_jobs_table", Run: queue.CreateTables},
	{Name: "2026_12_21_000001_create_orders_table", Run: createOrdersTable},
}

func createOrdersTable(ctx context.Context) error {
	err := schema.Create(ctx, "orders", func(table *schema.Blueprint) {
		table.ID()
		table.Integer("total")
		table.Boolean("shipped").Default(false)
	})
	if err != nil {
		return err
	}
	for _, total := range []int{10, 20, 30, 40, 50} {
		if _, err := db.Exec(ctx, "INSERT INTO orders (total) VALUES (?)", total); err != nil {
			return err
		}
	}

	return nil
}

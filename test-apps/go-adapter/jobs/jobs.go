package jobs

import (
	"context"

	"github.com/axvilab/wiretap/go/wiretap-laravel"
	"go.laravel.com/db"
)

var All = []any{ShipOrder{}}

// ShipOrder marks an order as shipped.
type ShipOrder struct {
	OrderID int64
}

func (j ShipOrder) Handle(ctx context.Context) error {
	id := wiretap.Dump(ctx, j.OrderID, "order to ship")
	_, err := db.Exec(ctx, "UPDATE orders SET shipped = 1 WHERE id = ?", id)

	return err
}

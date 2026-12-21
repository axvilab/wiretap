package routes

import (
	"context"
	"errors"
	"fmt"
	"log/slog"
	"os"
	"time"

	"github.com/axvilab/wiretap/go/wiretap-laravel"
	"go.laravel.com/cache"
	"go.laravel.com/config"
	"go.laravel.com/db"
	"go.laravel.com/httpclient"
	"go.laravel.com/mail"
	"go.laravel.com/queue"
	"go.laravel.com/routing"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"app/jobs"
)

func API(route *routing.Router, cfg *config.Config) {
	route.Get("/orders", orders)
	route.Get("/error", fail)
	route.Get("/panic", panics)
	route.Post("/validate", validate)
	route.Get("/outgoing", outgoing)
	route.Get("/ping", ping)
	route.Post("/mail", sendMail)
	route.Post("/secrets", secrets)
	route.Get("/stock", stock)
}

// orders reads the orders one by one, as an N+1 loop does, caches the count, and queues a job
// to ship the first.
func orders(r *web.Request) *web.Response {
	count, err := cache.Remember(r, "orders:count", time.Minute, func(ctx context.Context) (int64, error) {
		return db.SelectOne[int64](ctx, "SELECT COUNT(*) FROM orders")
	})
	if err != nil {
		return web.Fail(err)
	}
	for id := int64(1); id <= count; id++ {
		if _, err := db.SelectOne[int64](r, "SELECT total FROM orders WHERE id = ?", id); err != nil {
			return web.Fail(err)
		}
	}
	wiretap.Dump(r, count, "order count")
	slog.InfoContext(r, "Listed the orders", "count", count, "api_token", "e2e-log-token")
	if _, err := queue.Dispatch(r, jobs.ShipOrder{OrderID: 1}); err != nil {
		return web.Fail(err)
	}

	return web.Text(fmt.Sprintf("%d orders", count))
}

// stock counts the orders in one query and queues a job to ship the first: the end of the
// request that goes through the PHP, Rust and Go test apps.
func stock(r *web.Request) *web.Response {
	count, err := db.SelectOne[int64](r, "SELECT COUNT(*) FROM orders")
	if err != nil {
		return web.Fail(err)
	}
	if _, err := queue.Dispatch(r, jobs.ShipOrder{OrderID: 1}); err != nil {
		return web.Fail(err)
	}

	return web.Text(fmt.Sprintf("%d orders in stock", count))
}

func fail(*web.Request) *web.Response {
	return web.Fail(errors.New("Test exception"))
}

func panics(*web.Request) *web.Response {
	panic("Test panic")
}

func validate(*web.Request) *web.Response {
	var invalid validation.Errors
	invalid.Add("total", "The total must be positive.")

	return web.Fail(&web.InputError{Fields: invalid})
}

// outgoing calls this app's /api/ping, or OUTGOING_URL, an outgoing request.
func outgoing(r *web.Request) *web.Response {
	url := os.Getenv("OUTGOING_URL")
	if url == "" {
		url = "http://127.0.0.1:8000/api/ping"
	}
	res, err := httpclient.Get(r, url)
	if err != nil {
		return web.Fail(err)
	}

	return web.Text(fmt.Sprint(res.Status))
}

func ping(*web.Request) *web.Response {
	return web.Text("pong")
}

func sendMail(r *web.Request) *web.Response {
	err := mail.To(mail.Addr("customer@example.com")).Send(r, mail.Message{
		Subject: "Wiretap e2e",
		Text:    "Your order has shipped.",
	})
	if err != nil {
		return web.Fail(err)
	}

	return web.Text("sent")
}

func secrets(*web.Request) *web.Response {
	return web.Text("ok")
}

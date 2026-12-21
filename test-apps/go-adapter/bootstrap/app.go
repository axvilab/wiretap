package bootstrap

import (
	"github.com/axvilab/wiretap/go/wiretap-laravel"
	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/db/sqlite"

	"app/commands"
	"app/database/migrations"
	"app/jobs"
	"app/routes"
)

func Options() laravel.Options {
	return laravel.Options{
		Packages:      []laravel.Package{wiretap.New()},
		QueryListener: wiretap.Queries,
		HTTP:          wiretap.HTTP,

		Routes: laravel.Routes{
			API:    routes.API,
			Health: "/up",
		},
		Drivers:    []db.Driver{sqlite.Driver},
		Migrations: migrations.All,
		Commands:   commands.All,
		Schedule:   commands.Schedule,
		Jobs:       jobs.All,
	}
}

package wiretap

import (
	"time"

	"go.laravel.com/db"
)

func dbQuery(sql string) db.ExecutedQuery {
	return db.ExecutedQuery{SQL: sql, Duration: time.Millisecond, Dialect: db.SQLite, Connection: "default"}
}

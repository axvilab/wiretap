// A small Laravel Go app that sends its traces to Wiretap with the wiretap-laravel module.
package main

import (
	laravel "go.laravel.com"

	"app/bootstrap"
)

func main() {
	laravel.Run(bootstrap.Options())
}

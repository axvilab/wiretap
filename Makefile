# === Environment ===
up:
	docker compose up -d

down:
	docker compose down

logs:
	docker compose logs -f

logs-wiretap:
	docker compose logs -f wiretap

logs-frontend:
	docker compose logs -f frontend

# === Go server ===
go-test:
	docker compose exec wiretap go test ./...

go-build:
	docker compose exec wiretap go build -o wiretap ./cmd/wiretap/

go-sh:
	docker compose exec wiretap sh

# === Frontend ===
ui-build:
	docker compose exec frontend npm run build

ui-sh:
	docker compose exec frontend sh

# === PHP test app ===
# Runs on Laravel 12; for Laravel 13: LARAVEL=^13.0 make up
app-setup:
	docker compose exec app sh -c 'composer update --with "laravel/framework:$$LARAVEL"'
	docker compose exec app php artisan key:generate --force
	docker compose exec app php artisan migrate --force

app-sh:
	docker compose exec app bash

# === Traffic (run all test routes) ===
traffic:
	docker compose exec app bash /var/www/html/run-routes.sh http://localhost:8000

# === Tests ===
php-test:
	docker compose exec app composer test --working-dir=/var/www/packages/wiretap

# === PHP package tests in a throwaway container (no PHP on the host) ===
PHP_IMAGE ?= composer:2
PHP_RUN = docker run --rm -u $$(id -u):$$(id -g) -e HOME=/tmp -e COMPOSER_HOME=/tmp/composer \
	-v $(CURDIR):/repo -v wiretap-composer-cache:/tmp/composer/cache $(PHP_IMAGE)

package-test:
	$(PHP_RUN) sh -c 'cd /repo/php && composer update -q --no-interaction && vendor/bin/phpunit'

compat-test:
	$(PHP_RUN) sh -c 'cd /repo/tests/compatibility && composer update -q --no-interaction && vendor/bin/phpunit'

test-all:
	$(MAKE) go-test
	$(MAKE) php-test

# === Release ===
release:
	docker compose exec frontend npm run build
	docker build -t ghcr.io/axvilab/wiretap ./go-server

.PHONY: package-test compat-test up down logs logs-wiretap logs-frontend go-test go-build go-sh ui-build ui-sh app-setup app-sh traffic php-test test-all release

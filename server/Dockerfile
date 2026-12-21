# syntax=docker/dockerfile:1
# CI builds the binary and passes it in as the `build` stage (see .github/workflows/server.yml);
# a local `docker build` compiles it here.
FROM rust:1.99-trixie AS build
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target \
    CARGO_BUILD_JOBS=8 cargo build --release --locked && cp target/release/wiretap /wiretap

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --create-home wiretap \
    && mkdir -p /data /app/storage/app \
    && chown -R wiretap:wiretap /data /app
WORKDIR /app
COPY --from=build /wiretap /usr/local/bin/wiretap
USER wiretap
ENV APP_NAME=Wiretap \
    APP_URL=http://localhost:8080 \
    APP_ENV=production \
    LOG_CHANNEL=stderr \
    DB_CONNECTION=sqlite \
    DATABASE_URL=sqlite:///data/wiretap.sqlite?mode=rwc \
    DUCKDB_PATH=/data/wiretap.duckdb \
    CACHE_STORE=memory \
    QUEUE_CONNECTION=sync \
    WIRETAP_SPOOL_PATH=/data/spool \
    WIRETAP_MAIL_PATH=/data/mail \
    WIRETAP_KEY_PATH=/data/app.key
VOLUME /data
EXPOSE 8080 9090 4318 1025
HEALTHCHECK --interval=10s --timeout=3s --start-period=30s CMD curl -fsS http://127.0.0.1:${WIRETAP_WEB_PORT:-8080}/up || exit 1
CMD ["sh", "-c", "wiretap migrate --force && exec wiretap serve"]

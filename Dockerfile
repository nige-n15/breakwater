# syntax=docker/dockerfile:1
FROM node:24-trixie-slim AS assets
WORKDIR /app
COPY package.json package-lock.json .npmrc ./
RUN npm ci --no-audit --no-fund
COPY vite.config.ts tsconfig.json ./
COPY resources ./resources
COPY public ./public
RUN npm run build

# Keep this Debian release the same as the final stage.
FROM rust:1-trixie AS server
WORKDIR /app
COPY . .
# The caches make later deploys much faster. The binary must be copied out of them.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked && cp target/release/breakwater /breakwater

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --no-create-home breakwater
WORKDIR /app
COPY --from=server /breakwater ./breakwater
COPY --from=assets /app/public ./public
COPY resources/views ./resources/views
COPY lang ./lang
COPY deploy/entrypoint.sh /usr/local/bin/entrypoint.sh
RUN chmod +x /usr/local/bin/entrypoint.sh && ln -s /usr/local/bin/entrypoint.sh /usr/local/bin/breakwater

ENV APP_ENV=production APP_DEBUG=false APP_BASE_PATH=/app APP_NAME=Breakwater LOG_CHANNEL=stderr \
    SERVER_HOST=0.0.0.0 SERVER_PORT=8080 \
    SESSION_DRIVER=database CACHE_STORE=database QUEUE_CONNECTION=sync \
    DB_CONNECTION=sqlite DATABASE_URL="sqlite:///app/storage/app/database.sqlite?mode=rwc&journal_mode=wal&synchronous=normal"

EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/up || exit 1

ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]

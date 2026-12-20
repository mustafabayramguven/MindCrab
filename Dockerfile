# syntax=docker/dockerfile:1
# ---- build: static musl binary for any sub-application ------------------------
# Usage: docker build --build-arg APP=mindcrab|intcrab|daycrab|canvascrab|docscrab|statcrab .
FROM rust:1-alpine AS build
ARG APP=mindcrab
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY apps ./apps
COPY web-shared ./web-shared
RUN cargo build --release --locked -p "${APP}" \
    && strip "target/release/${APP}" \
    && cp "target/release/${APP}" /usr/local/bin/crab-app \
    && /usr/local/bin/crab-app --version | grep -q "^${APP} "

# ---- runtime ------------------------------------------------------------------
FROM alpine:3
ARG APP=mindcrab
ARG PORT=3436
RUN apk add --no-cache ca-certificates tzdata \
    && addgroup -g 1000 crab && adduser -D -u 1000 -G crab crab \
    && mkdir -p /data/vault && chown -R crab:crab /data
COPY --from=build /usr/local/bin/crab-app /usr/local/bin/crab-app
# Keep the app's own name too, so `docker exec <container> mindcrab ...` works as before.
RUN ln -s crab-app "/usr/local/bin/${APP}"
USER crab
# MINDCRAB_* for the full app, CRAB_* for the feature apps.
ENV MINDCRAB_VAULT=/data/vault \
    CRAB_VAULT=/data/vault \
    PORT=${PORT}
EXPOSE ${PORT}
VOLUME ["/data/vault"]
HEALTHCHECK --interval=30s --timeout=3s --start-period=10s \
    CMD wget -qO- "http://127.0.0.1:${PORT}/api/health" >/dev/null || exit 1
ENTRYPOINT ["crab-app"]
CMD ["serve"]

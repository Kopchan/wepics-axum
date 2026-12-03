# syntax=docker/dockerfile:1

# ---------------------------------------------------------------------------
# Build: compile the server and fetch the portable LGPL FFmpeg + libvips.
# ---------------------------------------------------------------------------
ARG RUST_IMAGE=rust:1-bookworm
ARG RUNTIME_IMAGE=debian:bookworm-slim

FROM ${RUST_IMAGE} AS build

ENV CARGO_TERM_COLOR=always

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        pkg-config \
        python3 \
        xz-utils \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src

# Download the tools before copying the sources, so changing a Rust file does
# not re-download FFmpeg and libvips. The GitHub API allows 60 unauthenticated
# requests per hour; pass a token as a BuildKit secret when building often:
#
#   docker build --secret id=github_token,src=token.txt -f docker/Dockerfile .
COPY scripts ./scripts
RUN --mount=type=secret,id=github_token,required=false \
    if [ -s /run/secrets/github_token ]; then \
        export GH_TOKEN="$(cat /run/secrets/github_token)"; \
    fi; \
    bash scripts/fetch-tools.sh all

COPY . .

# cargo-tools.sh points the linker (and the rpath baked into the binary) at the
# bundled tools/vips/lib, so the release binary matches the runtime layout.
RUN bash scripts/cargo-tools.sh build --release --locked

# ---------------------------------------------------------------------------
# Runtime: only the server, the frontend and the bundled media tools.
# ---------------------------------------------------------------------------
FROM ${RUNTIME_IMAGE} AS runtime

# FFmpeg and libvips ship their own shared libraries under /app/tools; the base
# image only supplies glibc and the C/C++ runtime. `setcap` lets the
# unprivileged user bind :80 and :443, and `curl` backs the health check.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        libcap2-bin \
        libgcc-s1 \
        libstdc++6 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --user-group --uid 10001 \
        --home-dir /home/wepics --shell /usr/sbin/nologin wepics

WORKDIR /app

COPY --from=build /src/target/release/wepics-server /app/wepics-server
COPY --from=build /src/public /app/public
COPY --from=build /src/runtime/tools /app/tools

RUN setcap cap_net_bind_service=+ep /app/wepics-server \
    && mkdir -p /home/wepics /data /media \
    && chown -R wepics:wepics /home/wepics /data /media

# Container layout. The media library lives at /media; everything the server
# writes (config.toml, SQLite database, cache, generated certificates) lives
# at /data. Every value can be overridden with the same environment variable.
ENV HOME=/home/wepics \
    PATH_DATA=/data \
    PATH_MEDIA=/media \
    PATH_PUBLIC=/app/public \
    SERVE_HOST=0.0.0.0 \
    SERVE_HTTP_PORT=80 \
    SERVE_HTTPS_PORT=443 \
    SERVE_BIND_ATTEMPTS=1

EXPOSE 80 443
VOLUME ["/data", "/media"]

USER wepics

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD curl -fsS http://127.0.0.1:80/health -o /dev/null || exit 1

CMD ["/app/wepics-server"]

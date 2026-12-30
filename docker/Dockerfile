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

# Windows checkouts can carry CRLF; bash rejects `set -euo pipefail\r`.
RUN sed -i 's/\r$//' scripts/*.sh

RUN --mount=type=secret,id=github_token,required=false \
    if [ -s /run/secrets/github_token ]; then \
        export GH_TOKEN="$(cat /run/secrets/github_token)"; \
    fi; \
    bash scripts/fetch-tools.sh all

# Copy the build inputs explicitly so `scripts/` keeps its normalized line
# endings and a source edit does not invalidate the downloaded tools.
COPY Cargo.toml Cargo.lock build.rs ./
COPY .cargo ./.cargo
COPY src ./src
COPY migrations ./migrations
COPY site ./site
COPY wepics-paths ./wepics-paths
COPY wepics-protocol ./wepics-protocol
# The workspace lists the launcher and desktop app even though the server image
# does not build them; Cargo needs every member manifest to resolve the
# workspace.
COPY wepics-launcher/Cargo.toml ./wepics-launcher/Cargo.toml
COPY wepics-launcher/build.rs ./wepics-launcher/build.rs
COPY wepics-launcher/src ./wepics-launcher/src
COPY wepics-app/Cargo.toml ./wepics-app/Cargo.toml
COPY wepics-app/build.rs ./wepics-app/build.rs
COPY wepics-app/src ./wepics-app/src

# cargo-tools.sh points the linker (and the rpath baked into the binary) at the
# bundled tools/vips/lib, so the release binary matches the runtime layout.
RUN bash scripts/cargo-tools.sh build --release --locked

# ---------------------------------------------------------------------------
# Runtime: only the server, the frontend and the bundled media tools.
# ---------------------------------------------------------------------------
FROM ${RUNTIME_IMAGE} AS runtime

# FFmpeg and libvips ship their own shared libraries under /app/tools; the base
# image only supplies glibc and the C/C++ runtime, plus `curl` for the health
# check. Low ports are allowed through a namespaced sysctl (see compose.yaml)
# instead of file capabilities: `setcap` puts the loader into secure-execution
# mode, which disables the `$ORIGIN` RPATH that locates the bundled libvips.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        curl \
        libgcc-s1 \
        libstdc++6 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --user-group --uid 10001 --no-create-home \
        --home-dir /home/wepics --shell /usr/sbin/nologin wepics

WORKDIR /app

COPY --from=build /src/target/release/wepics-server /app/wepics-server
COPY --from=build /src/site /app/site
COPY --from=build /src/runtime/tools /app/tools

RUN mkdir -p /home/wepics /data /media \
    && chown -R wepics:wepics /home/wepics /data /media

# Container layout. The media library lives at /media; everything the server
# writes (server.toml, SQLite database, cache, generated certificates) lives
# at /data. Every value can be overridden with the same environment variable.
ENV HOME=/home/wepics \
    PATH_DATA=/data \
    PATH_MEDIA=/media \
    PATH_SITE=/app/site \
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

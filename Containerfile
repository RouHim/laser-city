# syntax=docker/dockerfile:1

# Build stage: Alpine = musl host, so the release binary is static.
FROM rust:1-alpine AS build

# C toolchain for aws-lc-sys/ring/mimalloc, cmake for aws-lc-sys.
RUN apk add --no-cache build-base cmake nasm perl linux-headers pkgconfig \
    && rustup target add wasm32-unknown-unknown

# Prebuilt trunk (pinned, musl build) instead of compiling it from source.
ARG TRUNK_VERSION=0.22.3
ADD https://github.com/trunk-rs/trunk/releases/download/v${TRUNK_VERSION}/trunk-x86_64-unknown-linux-musl.tar.gz /tmp/trunk.tar.gz
RUN tar -xzf /tmp/trunk.tar.gz -C /usr/local/bin && rm /tmp/trunk.tar.gz

WORKDIR /app
COPY . .

# Frontend first: the server embeds crates/frontend/dist at compile time.
RUN cd crates/frontend && trunk build --release

# Static musl release binary (crt-static is the musl default; made explicit).
ENV RUSTFLAGS="-C target-feature=+crt-static"
RUN cargo build --release -p laser-city-server --target x86_64-unknown-linux-musl

# Runtime stage: scratch. Outbound TLS uses bundled webpki-roots, so no
# CA certificates or other files are needed. Docker provides resolv.conf.
FROM scratch
COPY --from=build /app/target/x86_64-unknown-linux-musl/release/laser-city-server /laser-city-server
USER 65534:65534
ENV LASER_CITY_BIND=0.0.0.0:8787
EXPOSE 8787
ENTRYPOINT ["/laser-city-server"]

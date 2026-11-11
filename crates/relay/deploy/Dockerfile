# a1pa-relay in a container, for anyone who hosts their own relay (docs/MOBILE.md, section 8.9).
# Build from the repository root:
#   docker build -f crates/relay/deploy/Dockerfile -t a1pa-relay .
#   docker run -d --restart=unless-stopped -p 8787:8787 a1pa-relay
# Put TLS in front (Caddy, Cloudflare...). Behind a proxy, add -e A1PA_RELAY_BEHIND_CLOUDFLARE=1
# (or A1PA_RELAY_CLIENT_IP_HEADER) and A1PA_RELAY_TRUSTED_PROXIES with the addresses the proxy
# connects from (default: loopback and private networks).

FROM rust:1.95-slim-trixie AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates/relay crates/relay
# The workspace with the relay as its only member.
RUN sed -i 's|members = \["crates/\*"\]|members = ["crates/relay"]|' Cargo.toml \
    && cargo build --release -p relay --bin a1pa-relay --no-default-features

FROM debian:trixie-slim
COPY --from=build /src/target/release/a1pa-relay /usr/local/bin/a1pa-relay
USER 65534:65534
ENV A1PA_RELAY_LISTEN=0.0.0.0:8787
EXPOSE 8787
ENTRYPOINT ["/usr/local/bin/a1pa-relay"]

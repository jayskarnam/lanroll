# Lanroll server, generic adapter. Build from the `server/` folder:
#   docker build -f adapters/generic/package/Dockerfile -t lanroll .
FROM rust:1-bookworm AS build
RUN apt-get update && apt-get install -y --no-install-recommends cmake clang && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p lanroll-server

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /nonexistent --shell /usr/sbin/nologin lanroll
COPY --from=build /src/target/release/lanroll-server /usr/local/bin/lanroll-server
USER lanroll
EXPOSE 8443 8444
ENTRYPOINT ["lanroll-server"]
CMD ["serve", "--config", "/config/lanroll.toml"]

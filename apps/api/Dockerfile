FROM rust:1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY apps/api ./apps/api
RUN cargo build --release -p crash-api
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libstdc++6 wget && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /src/target/release/crash-api /usr/local/bin/crash-api
ENV PORT=8080 CRASH_API_BIND=0.0.0.0 CRASH_DATA_DIR=/data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s CMD ["sh","-c","wget -qO- http://127.0.0.1:8080/api/v1/health >/dev/null"]
CMD ["crash-api"]

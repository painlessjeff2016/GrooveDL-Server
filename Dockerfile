FROM rust:1-bookworm AS builder
WORKDIR /app
COPY Cargo.toml ./
COPY src ./src
COPY migrations ./migrations
COPY docs/capabilities.json ./docs/capabilities.json
COPY tests/fixtures ./tests/fixtures
RUN cargo generate-lockfile && cargo test --locked -- --test-threads=1
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends sqlite3 && rm -rf /var/lib/apt/lists/*
RUN groupadd -g 10001 groove && useradd -u 10001 -g groove -M groove && mkdir /data && chown groove:groove /data
COPY --from=builder /app/target/release/groovedl-server /usr/local/bin/groovedl-server
USER groove
ENV DATABASE_URL=sqlite:///data/groovedl.db BIND_ADDR=0.0.0.0:8787
EXPOSE 8787
ENTRYPOINT ["/usr/local/bin/groovedl-server"]

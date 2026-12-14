FROM rust:1-bookworm AS builder
WORKDIR /app
COPY Cargo.toml ./
COPY src ./src
COPY migrations ./migrations
RUN cargo build --release

FROM debian:bookworm-slim
RUN groupadd -g 10001 groove && useradd -u 10001 -g groove -M groove && mkdir /data && chown groove:groove /data
COPY --from=builder /app/target/release/groovedl-server /usr/local/bin/groovedl-server
USER groove
ENV DATABASE_URL=sqlite:///data/groovedl.db BIND_ADDR=0.0.0.0:8787
EXPOSE 8787
ENTRYPOINT ["/usr/local/bin/groovedl-server"]

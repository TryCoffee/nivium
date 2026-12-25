# Nivium's sync server: one program, nothing else in the image. docs/SYNC.md says how to use it.
FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
RUN cargo build --release --locked && mkdir /data

FROM scratch
COPY --from=build /src/target/release/nivium-sync /nivium-sync
COPY --from=build --chown=1000:1000 /data /data
USER 1000:1000
VOLUME /data
EXPOSE 8377
ENTRYPOINT ["/nivium-sync"]
CMD ["--data", "/data", "--listen", "0.0.0.0:8377"]

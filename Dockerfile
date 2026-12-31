FROM node:24-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web ./
RUN npm run build

FROM rust:1-bookworm AS build
WORKDIR /src
# Dependencies are built in their own layer, so a source change does not rebuild them.
COPY Cargo.toml Cargo.lock ./
COPY crates/chat-bff/Cargo.toml crates/chat-bff/
COPY crates/mcp-client/Cargo.toml crates/mcp-client/
COPY crates/connect/Cargo.toml crates/connect/
RUN mkdir crates/chat-bff/src crates/mcp-client/src crates/connect/src \
    && echo 'fn main() {}' | tee crates/chat-bff/src/main.rs > crates/connect/src/main.rs \
    && touch crates/chat-bff/src/lib.rs crates/mcp-client/src/lib.rs \
    && cargo build --release --locked -p chat-bff \
    && rm -r crates/*/src
COPY crates crates
COPY --from=web /src/web/dist web/dist
# COPY keeps the files' mtimes, which can be older than the placeholder build.
RUN touch crates/*/src/*.rs && cargo build --release --locked -p chat-bff && mkdir /data

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /src/target/release/chat-bff /usr/local/bin/chat-bff
# Owned by the runtime user, so a new named volume is writable.
COPY --from=build --chown=nonroot:nonroot /data /data
VOLUME /data
EXPOSE 8070
ENV LLAMA_CHAT_CONFIG=/config/config.yaml
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --start-interval=1s CMD ["/usr/local/bin/chat-bff", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/chat-bff"]
CMD ["serve"]

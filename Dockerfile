# syntax=docker/dockerfile:1

FROM --platform=$BUILDPLATFORM node:22-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run check && npm run build

FROM rust:1.97.0-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY migrations migrations
COPY src src
COPY --from=web /src/web/dist web/dist
RUN cargo build --release --locked \
 && mkdir -p /out/data /out/config \
 && cp target/release/drivik /out/drivik

FROM gcr.io/distroless/cc-debian12:nonroot
ARG VERSION=dev
LABEL org.opencontainers.image.title="Drivik" \
      org.opencontainers.image.description="A private, self-hosted file drive" \
      org.opencontainers.image.source="https://github.com/a-mayur/drivik" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later" \
      org.opencontainers.image.version="${VERSION}"
COPY --from=build /out/drivik /usr/local/bin/drivik
COPY --from=build --chown=65532:65532 /out/data /data
COPY --from=build --chown=65532:65532 /out/config /config
ENV DRIVIK_BIND=0.0.0.0:8443 \
    DRIVIK_DATA_DIR=/data \
    DRIVIK_CONFIG_DIR=/config
VOLUME ["/data", "/config"]
EXPOSE 8443
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 CMD ["/usr/local/bin/drivik", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/drivik"]

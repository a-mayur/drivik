# syntax=docker/dockerfile:1

FROM --platform=$BUILDPLATFORM node:22-bookworm-slim AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run check && npm run build

FROM rust:1.97.0-bookworm AS build
# nasm: SIMD code for mozjpeg, which Minifold builds in.
RUN apt-get update && apt-get install -y --no-install-recommends nasm && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY migrations migrations
COPY src src
COPY --from=web /src/web/dist web/dist
RUN cargo build --release --locked \
 && mkdir -p /out/data /out/config \
 && cp target/release/drivik /out/drivik

FROM debian:trixie-slim
# The programs that shrink files and draw previews, each run as a separate process:
#   pngquant, gifsicle       PNG and GIF
#   libvips-tools, libheif   HEIC, AVIF, TIFF, animated WebP
#   qpdf, ghostscript        PDF
#   ffmpeg                   video and audio
#   VA-API drivers           Intel and AMD GPU video encoding
RUN apt-get update && apt-get install -y --no-install-recommends \
        pngquant gifsicle libvips-tools qpdf ghostscript ffmpeg mesa-va-drivers \
        $([ "$(dpkg --print-architecture)" = amd64 ] && echo intel-media-va-driver) \
        libheif-plugin-x265 libheif-plugin-libde265 libheif-plugin-aomenc libheif-plugin-dav1d \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 65532 --user-group --no-create-home --shell /usr/sbin/nologin drivik
ARG VERSION=dev
LABEL org.opencontainers.image.title="Drivik" \
      org.opencontainers.image.description="A private, self-hosted file drive" \
      org.opencontainers.image.source="https://github.com/a-mayur/drivik" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later" \
      org.opencontainers.image.version="${VERSION}"
COPY --from=build /out/drivik /usr/local/bin/drivik
COPY --from=build --chown=65532:65532 /out/data /data
COPY --from=build --chown=65532:65532 /out/config /config
# TMPDIR: temporary files of those programs hold file contents, and Drivik empties /data/tmp on every start.
ENV DRIVIK_BIND=0.0.0.0:8443 \
    DRIVIK_DATA_DIR=/data \
    DRIVIK_CONFIG_DIR=/config \
    TMPDIR=/data/tmp
USER 65532:65532
VOLUME ["/data", "/config"]
EXPOSE 8443
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 CMD ["/usr/local/bin/drivik", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/drivik"]

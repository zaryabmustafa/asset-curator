# UI -> embedded into a static binary -> empty image
FROM node:24-alpine AS ui
WORKDIR /ui
COPY ui/package.json ui/package-lock.json ./
RUN npm ci
COPY ui/ ./
RUN npm run build

FROM rust:1-alpine AS bin
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY --from=ui /ui/dist ui/dist
RUN cargo build --release

FROM scratch
LABEL org.opencontainers.image.title="Curator"       org.opencontainers.image.description="A self-hosted catalog for your Unity asset library"       org.opencontainers.image.licenses="MIT"
COPY --from=bin /src/target/release/curator /curator
# Unraid's nobody:users, not root; `user:` in docker-compose.yml overrides it. /assets and /data must be writable by it.
USER 99:100
ENV CURATOR_ROOT=/assets CURATOR_DATA=/data CURATOR_HOST=0.0.0.0
EXPOSE 8777
# no curl in an empty image: the binary asks the running server itself (GET /healthz)
HEALTHCHECK --interval=30s --timeout=10s --start-period=30s --retries=3 CMD ["/curator", "health"]
ENTRYPOINT ["/curator"]
CMD ["serve", "--watch"]

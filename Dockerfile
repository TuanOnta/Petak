# One image for `petak serve` and `petak collect`.

FROM node:22-slim AS web
WORKDIR /src/web
RUN npm install --global pnpm@11.22.0
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web ./
RUN pnpm exec vite build

FROM rust:1-slim-trixie AS server
WORKDIR /src
# The saved queries stand in for a database.
ENV SQLX_OFFLINE=true CARGO_TARGET_DIR=/target
COPY fixtures fixtures
COPY web/src/icons web/src/icons
COPY server server
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/target \
    cargo build --release --locked --manifest-path server/Cargo.toml --package petak-api \
    && cp /target/release/petak /petak

# No shell and no package manager, only certificates and the C library.
FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=server /petak /usr/local/bin/petak
COPY --from=web /src/web/dist /usr/share/petak/web
COPY LICENSE NOTICE /usr/share/petak/
ENV PETAK_LISTEN=0.0.0.0:8080 PETAK_WEB_DIR=/usr/share/petak/web
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=5s --start-period=20s CMD ["/usr/local/bin/petak", "health"]
ENTRYPOINT ["/usr/local/bin/petak"]
CMD ["serve"]

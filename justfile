# Run `just` to see every recipe.

set dotenv-load := true
set windows-shell := ["sh", "-cu"]

image := "petak:dev"

[private]
default:
    @just --list

# Install tools, start PostgreSQL 18 in Docker, and run migrations
setup:
    test -f .env || cp .env.example .env
    cargo deny --version >/dev/null 2>&1 || cargo install --locked cargo-deny
    cargo sqlx --version >/dev/null 2>&1 || cargo install --locked sqlx-cli --no-default-features --features postgres,rustls
    watchexec --version >/dev/null 2>&1 || cargo install --locked watchexec-cli
    pnpm --dir web install --frozen-lockfile
    pnpm --dir web exec playwright install chromium
    just database

# Start the database, and bring its tables up to date
database:
    docker compose up --detach --wait db
    cd server && cargo sqlx migrate run --source crates/petak-store/migrations

# API and web app with reload, on http://127.0.0.1:5173
[parallel]
dev: dev-api dev-web

# Without a shell in between, because watchexec hands the command over in pieces when SHELL is set on Windows
[private]
dev-api:
    watchexec --shell=none --restart --watch server/crates --watch web/src/icons --exts rs,sql,json,toml,yaml -- just dev-serve

# The queries are checked against the database while they compile, so new migrations have to be in it before that
[private]
dev-serve:
    cd server && cargo sqlx migrate run --source crates/petak-store/migrations
    cargo run --manifest-path server/Cargo.toml --package petak-api -- serve

# Waits for the API. Otherwise the first page asks a server that is still compiling
[private]
dev-web:
    @echo "The web app starts when the API answers. The first build takes a while."
    @until curl --silent --fail --output /dev/null "http://${PETAK_LISTEN:-127.0.0.1:8080}/api/health"; do sleep 1; done
    pnpm --dir web dev

# Format, lint, types, and unit tests. Run after every change
[parallel]
check: check-server check-web

[private]
check-server:
    cd server && cargo fmt --all --check
    cd server && cargo clippy --workspace --all-targets -- -D warnings
    cd server && cargo deny check
    cd server && cargo test --workspace --lib --bins
    cd server && cargo test --package petak-core --package petak-collector --test '*'

[private]
check-web:
    pnpm --dir web lint
    pnpm --dir web types
    pnpm --dir web test

# `check`, database tests, and whether the generated files are up to date
test: check
    cd server && cargo test --package petak-store --package petak-api
    just fresh

# Fail when a generated file does not fit the code
fresh:
    cd server && cargo sqlx prepare --workspace --check
    cargo run --quiet --manifest-path server/Cargo.toml --package petak-api -- openapi | diff - openapi.json
    cd web && pnpm exec openapi-typescript ../openapi.json --check --output src/api/schema.d.ts

# Playwright against the demo data
e2e *args:
    pnpm --dir web build
    cargo build --manifest-path server/Cargo.toml --package petak-api
    pnpm --dir web e2e {{ args }}

# Rebuild openapi.json and the web types from the Rust code, and the saved queries
api:
    cd server && cargo sqlx prepare --workspace
    cargo run --quiet --manifest-path server/Cargo.toml --package petak-api -- openapi > openapi.json
    pnpm --dir web run api

# Load data: `just seed demo`, `just seed shop` for a cluster that nobody has described yet, or `just seed big`
seed what:
    cargo run --quiet --release --manifest-path server/Cargo.toml --package petak-api -- seed {{ what }}

# Create an admin for local work
admin email="admin@example.com":
    cargo run --quiet --manifest-path server/Cargo.toml --package petak-api -- admin create --email {{ email }} --name Admin

# Measure the speed targets with 200,000 assets
speed:
    cd server && cargo test --release --package petak-api --test speed -- --ignored --nocapture

# Local kind cluster with sample workloads. It has a kubeconfig of its own, so your current context stays as it is
cluster:
    kind get clusters 2>/dev/null | grep -qx petak || kind create cluster --name petak --config deploy/kind.yaml --kubeconfig kubeconfig-petak --wait 180s
    kubectl --kubeconfig kubeconfig-petak --context kind-petak apply --filename deploy/samples.yaml
    kubectl --kubeconfig kubeconfig-petak --context kind-petak wait --for condition=available deployment --all --all-namespaces --timeout 240s

# Build the container image for `serve` and `collect`
image:
    docker build --tag {{ image }} .

# Install petak

petak is one container next to a PostgreSQL database. It holds one organization. Everyone who can sign in sees the
whole map, so put it where only your own people can reach it.

## What you need

- A Linux machine with Docker and Compose
- A name for it, such as `petak.example.com`, that people and your clusters can reach
- About 2 CPUs and 4 GB of memory for 200,000 assets

petak only works over HTTPS, because browsers do not send its session cookie over a plain connection. The one
exception is `localhost`.

## Start it

```sh
docker build --tag petak:0.1.0 .
cp deploy/petak.env.example deploy/petak.env   # then fill it in
docker compose --file deploy/compose.yaml --env-file deploy/petak.env up --detach
```

The example includes Caddy, which gets a certificate by itself. If something else already ends TLS for you, remove the
`proxy` service, and let your proxy pass on the `Host` header unchanged. petak compares it with the `Origin` of every
request that changes something.

Create the first admin. There is no default account.

```sh
docker compose --file deploy/compose.yaml --env-file deploy/petak.env \
  exec petak petak admin create --email you@example.com --name "Your name"
```

Now open your address and sign in. An admin who forgot their password gets a new one with
`petak admin password --email you@example.com`.

### Settings

| Variable | What it does | Default |
|---|---|---|
| `DATABASE_URL` | The PostgreSQL 18 database | Needed |
| `PETAK_LISTEN` | Address and port to listen on | `127.0.0.1:8080`, and `0.0.0.0:8080` in the container |
| `PETAK_PUBLIC_URL` | How people and collectors reach petak | The address in the browser |
| `PETAK_COLLECTOR_IMAGE` | The image that the collector file uses | `petak:` and the version |
| `PETAK_LOG` | How much to log, such as `debug` | `info,sqlx=warn` |

`GET /api/health` answers `200` while petak and its database are well.

## Connect a cluster

1. In petak, open **Sources**, then **Add a source**, and give the cluster a name.
2. Download `petak-collector.yaml`. It holds a token that petak shows only once.
3. Make sure that the cluster can pull the image in that file, and that it can reach your petak address.
4. Run `kubectl apply -f petak-collector.yaml`.

The collector can only get, list, and watch. It never asks for Secrets, and it does not store environment variables,
arguments, annotations, or the contents of ConfigMaps. Look at the ClusterRole in the file to check that.

If your petak uses a certificate from a private authority, mount that certificate into the collector, and point
`SSL_CERT_FILE` to it.

To read a cluster from your own machine instead, name the context yourself. petak never uses the selected one.

```sh
PETAK_TOKEN=... petak collect --server https://petak.example.com \
  --kubeconfig ~/.kube/config --context my-cluster --once
```

## Load a CSV file

Use **Add a source** and **CSV file**, or the command line:

```sh
petak import servers.csv --source "On-prem servers" --check   # only looks
petak import servers.csv --source "On-prem servers"
```

| Column | Needed | What it holds |
|---|---|---|
| `name` | Yes | |
| `type` | Yes | Such as `server` or `database`. Any other word shows up as an unknown type |
| `id` | No, but recommended | Something that never changes |
| `team` | No | The name of a team that exists in petak |
| `called_by` | No | Names or IDs of what calls it, separated by `;` |
| `runs_on` | No | The name or ID of its host |
| `namespace`, `technology` | No | |

A newer file for the same source replaces the old one. Rows with a problem are left out, and then nothing is marked as
missing.

## Back up and restore

Everything is in the database. Back it up every day, and before every upgrade.

```sh
alias dc='docker compose --file deploy/compose.yaml --env-file deploy/petak.env'

# Back up
dc exec -T db pg_dump --username petak --format custom petak > petak-$(date +%F).dump

# Restore into an empty database
dc stop petak
dc exec -T db dropdb --username petak --force petak
dc exec -T db createdb --username petak petak
dc exec -T db pg_restore --username petak --dbname petak --exit-on-error < petak-2026-12-24.dump
dc start petak
```

The dump shows an attacker what to hit first. Keep it as safe as the database itself.

## Upgrade

1. Back up.
2. Build or pull the new image, and change `PETAK_IMAGE` in `petak.env`.
3. Run the same `up --detach` command again. petak brings its tables up to date when it starts.
4. Download the collector file again, or change the image in the one you have. An older collector keeps working with a
   newer server.

There is no way back to an older version with a newer database. To go back, restore the backup from step 1 and start the
old image.

## When something is wrong

| What you see | What to do |
|---|---|
| "This request came from another site" when signing in | Your proxy changes the `Host` header. Pass it on unchanged |
| Signing in seems to work, but you stay on the same page | You are not on HTTPS, so the browser drops the cookie |
| "Some of it could not be read" at a source | The message says what. Check the ClusterRole of the collector |
| "Far fewer assets than last time" | Nothing was marked as missing. If it is right, an admin accepts it on the Sources page |
| "petak refused the token" in the log of the collector | Make a new token on the Sources page, and apply the new file |

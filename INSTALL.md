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

With a PostgreSQL of your own, take the normal `postgres:18` image. The `alpine` one works too, but saving a large cluster
takes more than twice as long there.

## Connect a cluster

1. In petak, open **Sources**, then **Add a source**, and give the cluster a name.
2. Download `petak-collector.yaml`. It holds a token that petak shows only once.
3. Make sure that the cluster can pull the image in that file, and that it can reach your petak address.
4. Run `kubectl apply -f petak-collector.yaml`.
5. Open the city. Kubernetes does not know which application calls which, so petak asks you. If you use network
   policies, most of the answers are one click.

A `team` or `owner` label on a workload, or on its namespace, becomes a rule for that team. petak shows you the rules
before it uses them.

The collector can only get, list, and watch. It never asks for Secrets, and it does not store environment variables,
arguments, annotations, or the contents of ConfigMaps. Look at the ClusterRole in the file to check that.

Connect every cluster as a source of its own. Two clusters often run the same applications in the same namespaces. petak
then says which one it is, as in "payment (Staging)", and never mixes them. The menu can show only one of them. You can
rename a source later.

If your petak uses a certificate from a private authority, mount that certificate into the collector, and point
`SSL_CERT_FILE` to it.

To read a cluster from your own machine instead, name the context yourself. petak never uses the selected one.

```sh
PETAK_TOKEN=... petak collect --server https://petak.example.com \
  --kubeconfig ~/.kube/config --context my-cluster --once
```

## Load a CSV file

Use **Add a source** and **CSV file**, or the command line. The container only sees files that you hand to it:

```sh
docker compose --file deploy/compose.yaml --env-file deploy/petak.env \
  run --rm --volume "$PWD/servers.csv:/servers.csv:ro" petak \
  import /servers.csv --source "On-prem servers" --check
```

With `--check` it only looks. Leave that out to import the file.

[`examples/order-system.csv`](examples/order-system.csv) is a small file to start from, and the
[README](README.md#start-with-a-csv-file) shows the map that it makes. Commas and semicolons between the columns both work.

| Column | Needed | What it holds |
|---|---|---|
| `name` | Yes | |
| `type` | Yes | Such as `server` or `database`. Any other word shows up as an unknown type |
| `id` | No, but recommended | Something that never changes |
| `team` | No | The name of a team that exists in petak |
| `called_by` | No | What calls it, separated by `;`. See below |
| `runs_on` | No | Its host |
| `namespace`, `technology` | No | |
| `address` | No | IP addresses or host names, separated by `;`. The search finds the asset by them |

`called_by` and `runs_on` take the name or ID of an asset in the same file, or in any other source. In a cluster,
`payment` means the workload, and not the Service in front of it. When several assets have the name, write where it is:
`payment-prod/payment`, or `staging/payment-prod/payment` with the name of the source first.

With an `address`, petak also connects your clusters to these servers: a Service with that outside name, or with that
address written down by hand, leads there.

A newer file for the same source replaces the old one. Rows with a problem are left out, and then nothing is marked as
missing.

## Link to petak from your alerts

Whoever is woken up by an alert has to know whom to call. This address opens the map of what the alert is about:

```
https://petak.example.com/open?q=payment-prod/payment-7d9f8b6c5d-x2x9k
```

It understands the name of a pod, even when that pod was replaced long ago, the names of workloads and servers, and
addresses such as `10.0.3.17:9100` or `https://shop.example.com/cart`. When it can mean several assets, petak shows all
of them. For example, in an alerting rule of Prometheus:

```yaml
annotations:
  petak: 'https://petak.example.com/open?q={{ $labels.namespace }}/{{ $labels.pod }}'
```

With several clusters, give each source the name that the cluster has in your alerts, and put that in front:

```yaml
annotations:
  petak: 'https://petak.example.com/open?q={{ $externalLabels.cluster }}/{{ $labels.namespace }}/{{ $labels.pod }}'
```

You can also paste the whole line of an alert into the search. There, petak reads the `cluster` label.

## Ask from the command line

This also works while the web app is down, because it reads the database itself.

```sh
docker compose --file deploy/compose.yaml --env-file deploy/petak.env run --rm petak impact legacy-fraud-vm
```

It says who is affected, whom to call, what people wrote down about it, and what changed before that. The name of a pod
works here too. Name several assets to see what happens when all of them fail. With `--json`, a script or a chat bot can
read the answer.

## Let a bot ask

A command in your chat, or a pipeline before a deployment, can ask the same question over HTTPS. Add a bot under
**Sources**, then **Bots**. Its token can only ask this. It cannot look at the map or change anything.

```sh
curl --header "Authorization: Bearer $PETAK_BOT_TOKEN" "https://petak.example.com/api/ask?q=payment-prod/payment-7d9f8b6c5d-x2x9k"
```

The answer is plain text that a chat can show as it is, or JSON with `&form=json`. When petak does not know the name, it
answers `404` and says what you may have meant.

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
   newer server, and a newer one with older permissions. Only the file of this version lets it read network policies,
   which are clues for who calls whom, and the labels of namespaces, which often name the team.

There is no way back to an older version with a newer database. To go back, restore the backup from step 1 and start the
old image.

## When something is wrong

| What you see | What to do |
|---|---|
| "This request came from another site" when signing in | Your proxy changes the `Host` header. Pass it on unchanged |
| Signing in seems to work, but you stay on the same page | You are not on HTTPS, so the browser drops the cookie |
| "Some of it could not be read" at a source | The message says what. Check the ClusterRole of the collector |
| "Far fewer assets than last time" | Nothing was marked as missing. If it is right, an admin accepts it on the Sources page |
| "petak refused the token" in the log of the collector | Make a new token on the Sources page, and apply the new file. The collector picks it up by itself within a few minutes |
| "Nothing has arrived for ..." at a source | The collector has stopped, or it cannot reach petak. Its log says which: `kubectl -n petak logs deploy/petak-collector` |

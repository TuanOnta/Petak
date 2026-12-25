# petak

**See what you run, who owns it, and what is affected when it fails.**

**Website: <https://tuanonta.github.io/petak-site/>**

![A company as a city. Someone opens the Payment team and picks one old server. Everything that needs it turns yellow, and the teams to call are listed. Then two failures at once spread over the whole city.](pictures/petak.gif)

*Petak* (peh-tahk) is Indonesian for a plot of land, and its first four letters, *peta*, mean map.

> **Early version.** It works and it is tested, but no real company has used it yet. Back up its database.

## The idea

A company runs thousands of servers, services, and databases. When one fails at night, people lose time finding out what it affects and who to call. Drawing every asset at once does not help, because nobody can read the result.

petak draws your infrastructure as a city:

- **A district is a team.** Assets without an owner get a district of their own.
- **A building is a group of assets**, so 96 identical pods are one building, not 96.
- **A line is a dependency.** Pick a building to see everything that needs it, and which teams to call.

## What you can ask it

| How does one asset reach another? | Who owns this? |
|---|---|
| ![Two routes from a load balancer to a database, and how petak knows about every step](pictures/routes.png) | ![Three servers without an owner, each with a suggestion and its reason](pictures/no-owner.png) |
| **What changed before it failed?** | **What can one failure take down?** |
| ![A list of changes by day, such as a new connection to an old server](pictures/changes.png) | ![Three servers that exist only once, although hundreds of assets rely on them](pictures/weak-spots.png) |
| **What if two things fail together?** | **And what it asks you: which application calls which?** |
| ![A cache and a service fail. Four teams are affected, and the message for them is one click away](pictures/what-if.png) | ![A list of applications. Network policies and names suggest what each one calls, and every answer connects one more island to the town](pictures/calls.png) |

It also answers in a terminal, when the web app itself is what fails:

```console
$ petak impact legacy-fraud-vm
legacy-fraud-vm holds up 630 assets in 4 teams.

  Call Payment (#team-payment)    payment, payment-api
  Call Merchant (#team-merchant)  merchant, merchant-api, merchant-gw
  Call Platform (#team-platform)  ing-checkout, lb-public
  Call Mobile (#team-mobile)      app, feed, app-api, feed-api, mobile-gw, mobile-edge

Changed lately, in it or in what it needs (UTC):
  23 Dec 17:49  payment started calling legacy-fraud-vm
```

## What it does

- Reads Kubernetes with read-only access, and never reads Secrets. With several clusters, it always says which one it means, or shows only one of them
- Reads CSV files for everything else, and finds the old server that a Service in your cluster leads to
- Finds owners with rules you can check and change, and drafts them from the labels of your workloads and namespaces
- Shows what is affected when something fails, and whom to call
- Opens from a link in any alert. A pod that is long gone, an IP address, or the whole line of a log is enough
- Shows how one asset reaches another, and how petak knows
- Remembers what changed, and warns when a source has stopped sending
- Keeps a note for every group: what to do, and a link to the runbook
- Finds weak spots, where one failure is enough
- Plans a maintenance: pick what will be away, and copy the message for everyone it affects
- Copies a map as a picture for your chat, and saves every list as a CSV file
- Answers bots: a command in your chat gets the same text as the terminal
- Runs on your own servers, with PostgreSQL as the only database
- Says "unknown" instead of guessing

Kubernetes cannot tell which application calls which. petak asks for that on one page, with clues from your network policies, and a CSV file can say it too. Live traffic data is planned for later.

## Install it

petak is one container next to a PostgreSQL database. [INSTALL.md](INSTALL.md) explains how to start it, connect a cluster, load a CSV file, back it up, and upgrade it.

## Try it on your own machine

You need Docker, [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22 or newer with [pnpm](https://pnpm.io), and [just](https://just.systems).

```sh
just setup                    # tools and a local database
just seed demo                # a small company that does not exist
just admin you@example.com    # your account, it asks for a password
just dev                      # then open http://127.0.0.1:5173
```

The film shows this small company. Nothing in the pictures is real. Press <kbd>Ctrl</kbd> <kbd>K</kbd> on any page to jump to an asset, a team, or another page.

`just seed shop` loads a small cluster instead, exactly as Kubernetes shows it. Nobody has said yet which application calls which, so petak asks you.

`just check` formats, lints, and runs the quick tests. `just test` adds the tests with a real database, and `just e2e` the ones in a browser. `just` alone lists everything else.

## License

[Apache License 2.0](LICENSE). Product names belong to their owners. The technology icons are letters, not company logos.

# petak

**See what you run, who owns it, and what is affected when it fails.**

*Petak* (peh-tahk) is Indonesian for a plot of land, and its first four letters, *peta*, mean map.

> **Early version.** It works and it is tested, but no real company has used it yet. Back up its database.

## The idea

A company runs thousands of servers, services, and databases. When one fails at night, people lose time finding out what it affects and who to call. Drawing every asset at once does not help, because nobody can read the result.

petak draws your infrastructure as a city:

- **A district is a team.** Assets without an owner get a district of their own.
- **A building is a group of assets**, so 96 identical pods are one building, not 96.
- **A line is a dependency.** Pick a building to see everything that needs it, and which teams to call.

## What it does

- Reads Kubernetes with read-only access, and never reads Secrets
- Reads CSV files for everything else
- Finds owners with rules you can check and change
- Shows what is affected when something fails, and whom to call
- Shows how one asset reaches another, and how petak knows
- Runs on your own servers, with PostgreSQL as the only database
- Says "unknown" instead of guessing

Kubernetes cannot tell which application calls which, so some connections come from a CSV file or from a person. Live traffic data is planned for later.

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

`just check` formats, lints, and runs the quick tests. `just test` adds the tests with a real database, and `just e2e` the ones in a browser. `just` alone lists everything else.

## License

[Apache License 2.0](LICENSE). Product names belong to their owners. The technology icons are letters, not company logos.

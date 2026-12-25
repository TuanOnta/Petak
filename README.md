<p align="center"><img src="pictures/logo.svg" width="72" alt=""></p>
<h1 align="center">petak</h1>
<p align="center"><b>See what you run, who owns it, and what is affected when it fails.</b></p>
<p align="center">
  <a href="https://tuanonta.github.io/petak-site/"><b>Website</b></a> &nbsp;·&nbsp;
  <a href="#read-the-map">Read the map</a> &nbsp;·&nbsp;
  <a href="#start-with-a-csv-file">CSV format</a> &nbsp;·&nbsp;
  <a href="#try-it">Try it</a> &nbsp;·&nbsp;
  <a href="INSTALL.md">Install</a>
</p>

<p align="center"><img src="pictures/hero.svg" width="100%" alt="A company as a city. One old server fails, and 630 assets of four teams turn yellow. The words next to it say: call Payment, Merchant, Platform, and Mobile."></p>

## What petak is

petak is a map of what your company runs. It reads your Kubernetes clusters and your lists of servers, and draws them as a city. Nobody can read a list of ten thousand names in the middle of the night. A city with streets and houses is something that everyone can read.

It is made for the moment when something fails. An alert says `legacy-fraud-vm`. You type that name, and petak answers:

| You want to know | petak says |
|---|---|
| **What is affected?** | 630 assets. They need this server, directly or through others |
| **Who has to know?** | Payment, Merchant, Platform, and Mobile, and where to reach them |
| **What changed before that?** | `payment` started calling this server yesterday |

It also helps on quiet days: to find out who owns an old server, or who has to know before a maintenance. You run petak on your own machines, and nothing leaves them.

> [!NOTE]
> **This is an early version.** It works and it is tested, but no real company has used it yet. Back up its database.

*Petak* (peh-tahk) is Indonesian for a plot of land, and its first four letters, *peta*, mean map.

## Read the map

petak calls every real thing an **asset**: one pod, one server, one database. Assets that do the same job are a **group**. On the map, every group is one building.

<table>
  <tr>
    <td width="33%" valign="top" align="center"><img src="pictures/signs/district.svg" width="210" alt="An empty plot with the name Payment on it"><br><b>A district is a team</b><br>Everything the team owns stands on it.</td>
    <td width="33%" valign="top" align="center"><img src="pictures/signs/building.svg" width="210" alt="One building with the label payment, times 96"><br><b>A building is a group</b><br>96 identical pods are one building, not 96. The label says ×96.</td>
    <td width="33%" valign="top" align="center"><img src="pictures/signs/line.svg" width="210" alt="A line between two buildings"><br><b>A line is a dependency</b><br>It leads from who calls to what is called.</td>
  </tr>
  <tr>
    <td valign="top" align="center"><img src="pictures/signs/tall.svg" width="210" alt="A tall building next to a low one"><br><b>Tall holds up a lot</b><br>The more relies on it, the taller it is.</td>
    <td valign="top" align="center"><img src="pictures/signs/journey.svg" width="210" alt="A green line and an orange line leave the same building"><br><b>The colour of a line is a journey</b><br>Such as Checkout. You name them. A white line has no name yet.</td>
    <td valign="top" align="center"><img src="pictures/signs/missing.svg" width="210" alt="A pale building with the label not seen since 08:52"><br><b>Pale is not there any more</b><br>Its source does not have it now. petak says since when.</td>
  </tr>
  <tr>
    <td valign="top" align="center"><img src="pictures/signs/affected.svg" width="210" alt="A yellow building"><br><b>Yellow is affected</b><br>It needs something that has failed.</td>
    <td valign="top" align="center"><img src="pictures/signs/failed.svg" width="210" alt="A red building"><br><b>Red has failed</b><br>Or you picked it, to see what would happen.</td>
    <td valign="top" align="center"><img src="pictures/signs/nobody.svg" width="210" alt="A red server on a dark red plot with the name No owner"><br><b>Dark red ground has no owner</b><br>Whatever stands there still needs a team.</td>
  </tr>
</table>

The picture at the top of this page shows the city from far away. There, one building stands for everything of one kind that a team runs, such as all its databases, and tall means many. Click a district to come closer.

### What the shapes mean

The shape says what kind of thing it is, and the icon on the roof says it more exactly.

<table>
  <tr>
    <td width="25%" valign="top" align="center"><img src="pictures/shapes/svc.svg" width="160" alt="A building with six sides"><br><b>Service</b><br><sub>service, API, web application, external API</sub></td>
    <td width="25%" valign="top" align="center"><img src="pictures/shapes/work.svg" width="160" alt="Four towers"><br><b>Workload</b><br><sub>deployment, container, batch job, CronJob</sub></td>
    <td width="25%" valign="top" align="center"><img src="pictures/shapes/db.svg" width="160" alt="A round building with three floors"><br><b>Storage</b><br><sub>database, object storage, file share, backup</sub></td>
    <td width="25%" valign="top" align="center"><img src="pictures/shapes/vm.svg" width="160" alt="A block with stripes"><br><b>Machine</b><br><sub>server, virtual machine, workstation, printer</sub></td>
  </tr>
  <tr>
    <td valign="top" align="center"><img src="pictures/shapes/net.svg" width="160" alt="A flat block"><br><b>Network</b><br><sub>load balancer, reverse proxy, CDN, DNS zone</sub></td>
    <td valign="top" align="center"><img src="pictures/shapes/gate.svg" width="160" alt="A block with a step"><br><b>Gate</b><br><sub>ingress, API gateway, firewall, VPN gateway</sub></td>
    <td valign="top" align="center"><img src="pictures/shapes/cache.svg" width="160" alt="A stack of square plates"><br><b>Cache</b><br><sub>cache, distributed cache, session store</sub></td>
    <td valign="top" align="center"><img src="pictures/shapes/queue.svg" width="160" alt="Three slabs in a row"><br><b>Queue</b><br><sub>queue, topic, message broker, event bus</sub></td>
  </tr>
</table>

petak knows [more than 350 types](web/src/icons/assets.json), and these are the most common ones. Anything else looks like a service, and keeps its own name.

### How to read a failure

<p><img src="pictures/read.svg" width="100%" alt="A map of the Mobile team while merchant-gw fails. The numbers on it are explained below."></p>

1. **Red is what fails.** Somebody picked `merchant-gw` to see what would happen.
2. **Follow the dashes.** A failure travels from what fails to whoever calls it, and from there to whoever calls that.
3. **Yellow is affected.** `app` calls `merchant-gw`, `app-api` calls `app`, and so on, up to `mobile-edge`.
4. **Violet is not affected.** `push` belongs to the same team, but it does not need `merchant-gw`. So its line stays pale.
5. **The sentence is the answer.** All yellow buildings together are 4 + 8 + 12 + 6 + 210 + 140 = 380 assets. The Mobile team owns them, so Mobile has to know.

petak says "is affected", and never "is down". It knows what depends on what. It does not know what is running right now.

## See it work

![Someone opens the Payment team and picks one old server. Everything that needs it turns yellow, and the teams to call are listed. Then two failures at once spread over the whole city.](pictures/petak.gif)

This is the real app, with a small company that does not exist. You can [try it on your own machine](#try-it).

## What you can ask

<table>
  <tr>
    <td width="50%" valign="top"><b>Who owns this?</b><br>petak lists what nobody owns, the most important first, and says who it may be.<br><br><img src="pictures/asks/owner.svg" width="100%" alt="3 assets have no owner. For each one petak suggests a team, such as Payment for legacy-fraud-vm, because only payment calls it."></td>
    <td width="50%" valign="top"><b>What changed before it failed?</b><br>It remembers what was added, what moved, and who started calling whom.<br><br><img src="pictures/asks/changes.svg" width="100%" alt="Four changes, such as: payment started calling legacy-fraud-vm, yesterday."></td>
  </tr>
  <tr>
    <td valign="top"><b>What can one failure take down?</b><br>A weak spot is something that others rely on, and that exists only once.<br><br><img src="pictures/asks/weak.svg" width="100%" alt="3 weak spots. 661 assets rely on the first one, 630 on the second, and 72 on the third."></td>
    <td valign="top"><b>What if two things fail together?</b><br>For a maintenance, pick everything that will be away. petak writes the message.<br><br><img src="pictures/asks/together.svg" width="100%" alt="597 assets in 4 teams are affected when redis-session and payment-api both fail."></td>
  </tr>
  <tr>
    <td valign="top"><b>How does one asset reach another?</b><br>petak shows every step on the way, and how it knows about it.<br><br><img src="pictures/asks/reach.svg" width="100%" alt="mobile-edge reaches pg-transactions by two routes of nine steps each. Both pass through merchant-gw."></td>
    <td valign="top"><b>And petak asks you: what calls what?</b><br>Kubernetes does not know that. petak finds clues, and never guesses.<br><br><img src="pictures/asks/calls.svg" width="100%" alt="cart may call cart-redis, because that is named after it. catalog may call elasticsearch, because a network policy allows it."></td>
  </tr>
</table>

It also answers in a terminal, for the day when the web app itself is what fails:

```console
$ petak impact legacy-fraud-vm
legacy-fraud-vm holds up 630 assets in 4 teams.

  Call Payment (#team-payment)    payment, payment-api
  Call Merchant (#team-merchant)  merchant, merchant-api, merchant-gw
  Call Platform (#team-platform)  ing-checkout, lb-public
  Call Mobile (#team-mobile)      app, feed, app-api, feed-api, mobile-gw, mobile-edge

Changed lately, in it or in what it needs (UTC):
  24 Dec 07:05  payment started calling legacy-fraud-vm
```

And there is more:

- **Opens from any alert.** Put a link into it. A pod that is long gone, an IP address, or a whole line of a log is enough.
- **Answers in your chat.** A bot gets the same text as the terminal, and can ask nothing else.
- **Keeps notes.** What to do when it fails, with a link to the runbook.
- **Finds owners by rules.** petak drafts them from your labels, and you check them.
- **Goes into a chat or a report.** Copy a map as a picture, or save a list as a CSV file.
- **Keeps several clusters apart.** It always says which one it means, or shows only one of them.
- **Says when it is out of date.** You see it when a source has stopped sending.

## Start with a CSV file

You do not need Kubernetes. **One row is one building**, and two columns are enough:

```csv
name,type
shop-web,web application
shop-db,database
```

With more columns, petak also knows who owns it, and what depends on it. This is [`examples/order-system.csv`](examples/order-system.csv), a small system for orders on one old server:

```csv
id,name,type,team,called_by,runs_on,technology,address
A-01,shop-lb,load balancer,Platform,,,HAProxy,shop.example
A-02,orders,web application,Payment,shop-lb,,Java,
A-03,invoices,batch job,Payment,,old-server,Python,
A-04,orders-db,database,Data,orders;invoices,old-server,PostgreSQL,192.0.2.21
A-05,orders-cache,cache,Data,orders,,Redis,
A-06,orders-queue,queue,Data,orders;invoices,,RabbitMQ,
A-07,old-server,server,Platform,,,Ubuntu,192.0.2.10
A-08,label-printer-pc,workstation,,invoices,,Windows Server,192.0.2.30
```

Eight rows make this map of eight buildings. The numbers show what became of the row `A-04`:

<p><img src="pictures/row.svg" width="100%" alt="The row orders-db, database, Data, orders and invoices, old-server, PostgreSQL, and below it the map that the file makes. The numbers on it are explained in the table."></p>

| | Column | What you write | What it becomes |
|---|---|---|---|
| **1** | `name` | **Needed.** What people call it | The label |
| **2** | `type` | **Needed.** Such as `database` or `server` | The [shape and the icon](#what-the-shapes-mean) |
| **3** | `team` | A team that petak already knows | The district. Leave it empty when nobody owns it |
| **4** | `called_by` | Who calls it: names or IDs, with `;` between them | One line from each of them |
| **5** | `runs_on` | The name or ID of its host | A line to the host. When the host fails, this is affected |
| **6** | `technology` | Such as `PostgreSQL` | The badge on the label |
| | `id` | Something that never changes, such as an inventory number | Nothing you see. With it, petak knows an asset again after you rename it |
| | `address` | IP addresses or host names, with `;` between them | The search finds it by them |
| | `namespace` | Such as `payment-prod` | Rules can find the team by it |

### Load your file

1. **Add your teams first.** Open **Sources**, and then **Teams**. petak never makes a team out of a word in a file, because a typing mistake would become a district.
2. **Choose the file.** Open **Sources**, press **Add a source**, and choose **CSV file**. petak shows what it takes every column for, and which rows have a problem. Nothing is on the map before you press **Import**.
3. **Load a newer one when things change.** It replaces the old one. What it does not list any more turns pale, and what people decided stays.

Good to know:

- The columns can stand in any order, and names such as `Hostname`, `Kind`, `Owner`, `IP`, or `Used by` work too.
- Commas and semicolons between the columns both work, because Excel writes semicolons in some languages. With semicolons, a list needs quotes, as in `"orders;invoices"`. Excel does that by itself.
- Save the file as UTF-8. It can have up to 200,000 rows and 50 MB.
- `called_by` and `runs_on` also find what is in your clusters, such as `payment-prod/payment`.

<details>
<summary><b>When petak does not like a row</b></summary>
<br>

It leaves out that row, loads all the others, and says why. Then it also marks nothing as gone, because the file is not complete.

| petak says | What to do |
|---|---|
| There is no team called Marketing | Add the team first, or leave the cell empty |
| There is no asset called wbe | Look for a typing mistake in `called_by` or `runs_on` |
| Several assets are called app | Write the `id` of the right one |
| Row 2 is the same asset | Two rows have the same `id`. Without one, they have the same type and name |
| Choose which column holds the name | Write the names of the columns into the first row, or choose the right column on that page |

</details>

## Connect Kubernetes

petak finds your workloads, Services, Ingresses, volumes, and nodes by itself, and connects them as far as Kubernetes knows. Add a source, download the file that petak makes for you, and run `kubectl apply -f petak-collector.yaml`.

**It looks, and never touches.** It can only get, list, and watch. It never asks for Secrets, and it does not store environment variables. [Read every permission](server/crates/petak-api/src/petak-collector.yaml) before you apply it.

A file and a cluster work together. When a Service leads to a server outside of the cluster, petak finds that server in your CSV file by its address.

## Try it

You need Docker, [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22 or newer with [pnpm](https://pnpm.io), and [just](https://just.systems).

```sh
git clone https://github.com/TuanOnta/Petak.git
cd Petak
just setup                    # tools and a local database, this takes a while
just seed demo                # a small company that does not exist
just admin you@example.com    # your account, it asks for a password
just dev                      # then open http://127.0.0.1:5173
```

Then press <kbd>Ctrl</kbd> <kbd>K</kbd>, type `legacy-fraud-vm`, and find out who to call. The file [`examples/order-system.csv`](examples/order-system.csv) loads as it is, because the small company has the same three teams.

With `just seed shop` instead of `just seed demo`, you get a small cluster exactly as Kubernetes shows it. Nobody has said yet which application calls which, so petak asks you.

`just check` formats, lints, and runs the quick tests. `just test` adds the tests with a real database, and `just e2e` the ones in a browser. `just` alone lists everything else.

## Run it for your company

<p><img src="pictures/runs.svg" width="100%" alt="Kubernetes and CSV files lead to petak, which is one container and PostgreSQL. Answers go to the map in a browser, and to alerts, a chat, and a terminal."></p>

petak is one container next to a PostgreSQL database. About 2 CPUs and 4 GB of memory are enough for 200,000 assets. The [install guide](INSTALL.md) has every step:

[Start it](INSTALL.md#start-it) &nbsp;·&nbsp; [Connect a cluster](INSTALL.md#connect-a-cluster) &nbsp;·&nbsp; [Load a file](INSTALL.md#load-a-csv-file) &nbsp;·&nbsp; [Link it from your alerts](INSTALL.md#link-to-petak-from-your-alerts) &nbsp;·&nbsp; [Let a bot ask](INSTALL.md#let-a-bot-ask) &nbsp;·&nbsp; [Back it up](INSTALL.md#back-up-and-restore) &nbsp;·&nbsp; [Upgrade it](INSTALL.md#upgrade)

## Before you install it

**Does it find every connection by itself?** No. It reads Services, Ingresses, and network policies. What an application calls, a person or a CSV file has to say. Live traffic data is planned for later.

**Does it ever guess?** No. Every line and every owner has a stored reason. When petak does not know, it says "unknown".

**Who can see the map?** Everyone who can sign in sees all of it. So put petak where only your own people can reach it.

**Does it send anything to the outside?** No. The web app asks no other site for anything, and the database is yours.

**Does it work on a phone?** No. It needs a laptop, or a larger screen.

## License

[Apache License 2.0](LICENSE). Nothing in the pictures is real. Product names belong to their owners, and the technology icons are letters, not company logos.

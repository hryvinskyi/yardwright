# Running the server

The server is one process on one SQLite file. It speaks plain HTTP on port 8080 and expects a proxy in front of it to
terminate TLS. This page covers the image, a trial on your own computer, the compose example behind Caddy in both TLS
modes, running behind a CDN, configuration, notifications through Slack, Telegram and email, the GitHub tokens of
members, turning the tracker on and what it writes and reads, members joining and leaving, making, naming and deleting
projects, how long records are kept, code graphs, snapshots and restore, moving a project to another server, matching by
meaning, upgrades, upgrading from dibs, the lock file and the GHCR package.

## The image

Releases publish `ghcr.io/hryvinskyi/yw:<version>` (and `latest` for a stable release). The image holds one binary,
`/yw-server`, which is its entrypoint, so a subcommand is whatever follows the image name:

```sh
docker run --rm ghcr.io/hryvinskyi/yw:latest --version
docker run --rm ghcr.io/hryvinskyi/yw:latest restore /snapshots/<snapshot> --to /data/yw.db
```

- It runs as the unprivileged user `65532`, from a minimal base with no shell.
- `/data` holds the database and `/snapshots` the snapshots; both are volumes. A named volume starts out writable by the
  user. A bind-mounted directory is not: hand it over once with `chown 65532:65532 <dir>`.
- The image sets `YW_DATABASE=/data/yw.db` and `YW_SNAPSHOT_DIR=/snapshots`, so snapshots are on by default.
- It carries the files of the embedding model in `/models/bge-small-en-v1.5` and sets `YW_EMBED_MODEL_DIR` to that
  directory, so items are matched by meaning by default. See [Matching by meaning](#matching-by-meaning).
- It has no shell, so it carries no `HEALTHCHECK`. Probe `GET /health` from your orchestrator or monitor: it answers
  `{"ok":true}` without a token and reads nothing.
- To run a command in a running container, give the binary's full path:
  `docker compose exec yw /yw-server admin snapshot`.

Build it yourself from the repository root, which is the build context:

```sh
docker build -f deploy/Dockerfile -t yw-server .
```

## A trial on your own computer

`yw try` starts a server for one person, in a container on the computer it runs on. The git repository it runs in is the
project. It needs Docker or Podman, and takes the first of the two that is installed, runs its containers on this
computer and answers. Before it makes anything, it lists what it will make and asks. `--yes` agrees in advance; without
it and without a terminal, nothing is made and the exit status is 2.

| What it makes | Where |
|---|---|
| A container and a volume, both named `yw-try-<id>` with the label `yw.try=<id>` | in Docker or Podman |
| The image `ghcr.io/hryvinskyi/yw:<version>`, of the same version as `yw` | in Docker or Podman |
| The settings file `.yw.toml`, and the line `/.yw.toml` that keeps git from listing it | the top of the repository, and `.git/info/exclude` |
| The sign-in of the project's admin, who is you | the [credentials file](../README.md#configuring-a-client) |
| A note of all this, by which `yw try` finds it again | `tries/` in yw's state directory |

The project has the folder's name, and one area, `all`, which covers every path.

- **Start it again** with `yw try`, for instance after the computer was restarted. It has the same address and the same
  data. When somebody removed the container, `yw try` makes another over the same volume, and it writes the settings
  file again when that is gone. When the volume is gone, so is the data, and `yw try` says so and makes nothing.
- **Stop it** with `yw try --stop`. **Remove it** with `yw try --remove`, which asks first, because the data goes with
  it, and so does what yw noted of its runs. The image stays, and so do the branches and worktrees of the runs. A
  settings file that you changed stays too, and the command says so. When it still leads to the trial, git lists it
  again, and you delete it before the next `yw try`. While `yw run listen` or a run works with the trial, nothing is
  removed (`state_in_use`, exit status 1).
- **When a step fails**, `yw try` takes back what it had made, and names what it could not take back. The next `yw try`,
  or `yw try --remove`, tries that again, and so it does after a removal that did not get to its end. It touches only
  what carries its own label, and nothing while `yw run listen` or a run works with the trial.
- **The address** is `http://127.0.0.1` with a port from 20000 to 29999, so no other computer reaches the server. Other
  users of the same computer do, and need a token to sign in, as anywhere.
- **In a browser**, all yw servers at `127.0.0.1` share one sign-in, whatever their ports. Signing in to the trial ends
  the sign-in to another of them, and the other way round.
- **The version** stays the one it was made with, also after `yw self-update`.

What it refuses, with nothing made:

| Message | What to do |
|---|---|
| `neither Docker nor Podman was found` | Install one of them. |
| `… does not answer` | Start Docker Desktop, the Docker service or the Podman machine. |
| `… is connected to …, which may be another computer` | Connect it to this computer: unset `DOCKER_HOST` or `CONTAINER_HOST`, or choose another context or connection. Docker over SSH is refused even when the address is this computer's. |
| `This repository works with the project … already` | Nothing: the repository has its server. `yw open` shows the board. |
| `… is not as yw try wrote it` | An earlier trial is gone, and you had changed its settings file, which still leads to it. Delete the file. |
| `YW_TOKEN is set` | Unset it. Every command would sign in with it in place of the trial's sign-in. |

The image is built for x86-64. On another processor the server runs in emulation, more slowly; Docker Desktop and the
Podman machine have it, and on Linux you install it (QEMU with `binfmt_misc`). On Windows everything works but
[runs](#local-runs), which need macOS or Linux.

See the parts of every trial on a computer with `docker ps --all --filter label=yw.try` and
`docker volume ls --filter label=yw.try`, or the same with `podman`.

## Deploying with the compose example

`deploy/compose.example.yml` runs two services on a private network: `yw`, with no published port, and `caddy`, which
terminates TLS and is the only thing the host publishes. The compose project is named `yw`, so it never depends on
the directory's name and does not collide with another stack on the host.

```sh
mkdir yw && cd yw
# the files of deploy/, from a clone of the repository at the tag of the release you run
cp compose.example.yml compose.yml
cp Caddyfile.example Caddyfile
cp .env.example .env              # edit YW_HOST at least
mkdir -p data snapshots certs
sudo chown 65532:65532 data snapshots
cp /path/to/cert.pem /path/to/key.pem certs/
docker compose up -d
```

Create the first project and its admin. The command prints the admin's token alone on standard output, once:

```sh
docker compose exec yw /yw-server admin init --project widgets --admin alice --name "Alice Example"
```

Hand the token over through a password manager, never chat or email. Further members join with an invitation: see
[Invite a person](#invite-a-person).

The compose file pins the subnet of the `edge` network to `172.31.250.0/24`. `YW_TRUSTED_PROXIES` in `.env` names
that subnet, which is how the server knows that the address Caddy forwards is to be believed. Change both together if
the subnet collides with one of your own.

Pin `YW_VERSION` in `.env` to a release instead of `latest`, and pin the Caddy image by digest in a deployment you
keep. Caddy runs with a read-only filesystem, no Docker socket and no admin API. Because the admin API is off, a changed
Caddyfile takes effect with `docker compose restart caddy`.

### TLS from certificate files (the default)

`deploy/Caddyfile.example` serves `{$YW_HOST}:{$YW_PORT}` with the pair mounted read-only at
`/certs/cert.pem` and `/certs/key.pem`, and turns Caddy's automatic HTTPS off. It fits a CDN's origin certificate, a
corporate CA's certificate or any pair managed outside Caddy. Replace the files and restart Caddy when the pair is
renewed. `YW_PORT` is the port Caddy listens on, inside the container and on the host (443 by default).

### Caddy's automatic HTTPS

For a host with a public name that Caddy can prove it owns, `deploy/Caddyfile.auto.example` lets Caddy obtain and renew
the certificate itself. Use it as `Caddyfile` and change the compose file in three places:

1. Publish ports `80:80` and `443:443` on the `caddy` service (the challenge arrives on 80 or 443).
2. Replace the `/data` tmpfs of the `caddy` service with a persistent volume (`caddy-data:/data`, declared under
   `volumes:`). That is where Caddy keeps its certificates and account; on a tmpfs it would ask for new ones at every
   start and meet the certificate authority's rate limits.
3. Drop the `./certs:/certs:ro` mount.

No DNS-provider plugin and no provider credentials are involved: this mode needs the host reachable on 80 or 443.

### Behind a CDN

When a CDN sits between the visitors and the server, the address Caddy sees is the CDN's. The server limits failed
sign-ins per client address, so it needs the visitor's address, and it must take it from a header only when the peer is
a proxy it trusts.

- `deploy/Caddyfile.cdn.example` makes Caddy believe the CDN's client-address header only from the CDN's own address
  ranges (`trusted_proxies static …`, `client_ip_headers …`), and writes the address it resolved into a header for the
  server (`header_up X-Edge-Client-IP {client_ip}`). A peer that reached the port without passing the CDN therefore
  cannot forge it: Caddy overwrites the header. Put the ranges your CDN publishes in place of the example ones, and the
  header your CDN uses (a name such as `CF-Connecting-IP` is typical) in place of `X-Edge-Client-IP`.
- In `.env` set `YW_TRUST_PROXY=1`, `YW_TRUSTED_PROXIES` to the `edge` subnet and `YW_CLIENT_IP_HEADER` to the
  header the Caddyfile writes.
- **Firewall.** The published port should admit the CDN's ranges alone. Traffic to a port Docker
  publishes is forwarded to the container, not delivered to the host, so the rules a host firewall such as `ufw` keeps
  for incoming traffic never see it and a `ufw deny` does not close the port. Put the restriction in the `DOCKER-USER` chain, which Docker consults before its own
  rules, or bind the published port to an address a firewall in front of the host controls.
- **Event streams.** An idle `/v1/events/stream` sends a comment line (`: keep-alive`) every 25 seconds. That of the
  pages, `/ui/events/stream`, sends an event named `alive` as soon as it is open and every 10 seconds while it is idle;
  a page that hears nothing for 15 seconds closes the stream and opens another. Both answer with
  `Cache-Control: no-cache, no-transform` and `X-Accel-Buffering: no`. The CDN must not buffer, cache or compress
  either of them, and its idle timeout for a connection must exceed 25 seconds. A proxy that holds the pages' stream
  back leaves every page opening it again and again. Caddy is configured with `flush_interval -1` and no `encode`
  directive for the same reason.
- **Challenges.** A CDN's bot or WAF challenge answers non-browser clients with an HTML page. The `yw` command line,
  its hooks and the MCP server are non-browser clients; exempt `/v1/*` and `/health` from challenges, or the clients
  report a server that answers nonsense. The pages under `/ui` are for browsers and can stay challenged.

## Configuration

The server reads its configuration from environment variables once, when it starts. An empty value counts as not set.
A value the server refuses stops it with status 2 and a sentence naming the variable.

Each variable is also read under its older name, `DIBS_` in place of `YW_` (`DIBS_LOG` for `YW_LOG`), when the `YW_`
name is unset, empty or only spaces. The server then logs a warning naming both, once; rename the variable. Both names set to the
same value log nothing. Both set to different values: the `YW_` name is used, and a warning says the older one is
ignored. `YW_DATABASE` and `YW_SNAPSHOT_DIR` are the exception: set beside a `DIBS_DATABASE` or `DIBS_SNAPSHOT_DIR`
of another value, they stop every command but `restore` with status 2 and a sentence naming both, before any
database is opened. The image sets `YW_DATABASE` and `YW_SNAPSHOT_DIR` itself, so an older name in your environment
file would otherwise lose to the image's value, and the server would serve an empty database. Rename the older
variable, or remove it.

| Variable | Default | Meaning |
|---|---|---|
| `YW_DATABASE` | none; required | The path of the SQLite database file. Created by `admin init` when it does not exist. When it names a `yw.db` that does not exist and a `dibs.db` sits beside it, every command but `restore` opens that `dibs.db`, logs at start-up that it does, and never renames it. |
| `YW_CODE_DATABASE` | the path in `YW_DATABASE` with `.code` added | The file of the [code graphs](#code-graphs) members share, or `off` to keep none. Refused when it, or a file that is kept beside it (`.lock`, `-wal`, `-shm`, `-journal`), is the database, a file beside that, or the snapshot directory. |
| `YW_LISTEN` | `0.0.0.0:8080` | The address and port to listen on. |
| `YW_TRUST_PROXY` | `0` | `1` to take the client's address from a proxy; needs `YW_TRUSTED_PROXIES`. |
| `YW_TRUSTED_PROXIES` | none | The proxies' addresses, comma-separated, each an IP or a CIDR block (`172.31.250.0/24`). |
| `YW_CLIENT_IP_HEADER` | `X-Forwarded-For` | The header a trusted proxy names the client in. |
| `YW_LOG` | `info` | The most detailed level logged: `error`, `warn`, `info`, `debug`, `trace` or `off`. |
| `YW_SNAPSHOT_DIR` | none (snapshots off) | The directory snapshots are written into. It must exist. |
| `YW_SNAPSHOT_EVERY` | `6h` | The time between snapshots: a whole number and `s`, `m`, `h` or `d`, from `1m` to `30d`. |
| `YW_SNAPSHOT_KEEP` | `28` | How many of the newest snapshots are kept, 1 to 10000. |
| `YW_NEW_PROJECTS` | `operator` | Who makes projects on this server: `operator`, with `yw-server admin init` alone, or `admins`, when the admin of any project here may make another one too. See [Make a project](#make-a-project). |
| `YW_FILES_LIMIT` | `1GB` | How much the files attached in one project hold together: a whole number and `MB` or `GB`, or `0` to take no files. See [Files](#files). |
| `YW_MIN_CLIENT` | none (every client served) | The oldest `yw` client served, a release version such as `0.4.0`; older ones are answered `426`. See [Client versions](#client-versions). |
| `YW_LATEST_CLIENT` | none (no update recommended) | The `yw` release clients are told to update to; not older than `YW_MIN_CLIENT`. |
| `YW_PUBLIC_URL` | none; required with any channel below | The address members open yw at in a browser, such as `https://yw.example.com`. Every notification links below it. See [Notifications](#notifications). |
| `YW_SUPPORT_URL` | none (a new public issue of yw on GitHub) | Where *Report a problem with Yardwright* in the settings of the pages leads: the `https://` address of a page of yours, without a user name or a password. The members copy the text of the report and say the rest there. A wrong value stops the start. |
| `YW_SLACK_BOT_TOKEN` | none (no Slack) | The token of the server's Slack bot. |
| `YW_TELEGRAM_BOT_TOKEN` | none (no Telegram) | The token BotFather gave the server's Telegram bot: its id, a colon and at least 30 letters, digits, `-` or `_`. Needs `YW_TELEGRAM_BOT_NAME`. |
| `YW_TELEGRAM_BOT_NAME` | none | The bot's username, such as `acme_yw_bot` (a leading `@` is dropped). Needs `YW_TELEGRAM_BOT_TOKEN`. |
| `YW_SMTP_HOST` | none (no email) | The mail server mails are sent through. Every other `YW_SMTP_*` variable needs it. |
| `YW_SMTP_PORT` | `587` | The mail server's port, 1 to 65535. |
| `YW_SMTP_SECURITY` | `starttls` | `starttls`, `tls` (TLS from the first byte, usually port 465) or `none`. `none` is refused for a host other than `localhost`, `127.0.0.1` or `::1`. |
| `YW_SMTP_USERNAME`, `YW_SMTP_PASSWORD` | none (no login) | The account the server logs in with; both or neither. |
| `YW_SMTP_FROM` | none; required with `YW_SMTP_HOST` | The sender of the mails, such as `yw <yw@example.com>`. |
| `YW_MAIL_SIGN_IN` | `on` | Whether members may sign in to the pages with a link sent by mail, on a server with `YW_SMTP_HOST`: `on` or `off`. See [Signing in by mail](#signing-in-by-mail). |
| `YW_EMBED_MODEL_DIR` | none (matching by meaning off); the image sets it | The directory holding the embedding model's files. See [Matching by meaning](#matching-by-meaning). |
| `YW_EMBED_THREADS` | half the host's cores, at least 1 | How many threads the embedding model's work takes, a whole number of at least 1. Needs `YW_EMBED_MODEL_DIR`. |
| `YW_TOKEN_KEY_FILE` | none (no GitHub tokens kept) | The file of the key members' GitHub tokens are encrypted under: exactly 32 bytes, readable by its owner alone. See [GitHub tokens of members](#github-tokens-of-members). |
| `YW_GITHUB_API_URL` | `https://api.github.com` | The base address of GitHub's API, without `/graphql`: an `http://` or `https://` address, a trailing `/` dropped. The server checks members' tokens, writes to the tracker and reads its boards there. See [GitHub tokens of members](#github-tokens-of-members). |

`YW_SNAPSHOT_EVERY` and `YW_SNAPSHOT_KEEP` without `YW_SNAPSHOT_DIR` are refused, and so are `YW_EMBED_THREADS`
without `YW_EMBED_MODEL_DIR` and a channel without
`YW_PUBLIC_URL` or a variable without the one it comes with. With `X-Forwarded-For` the
client is the right-most address outside the trusted set; any other header is read as one address. A malformed header
from a trusted proxy falls back to the proxy's address and logs a warning.

The server logs JSON lines to standard output. The request log gives each answer's status and how long it took; it
names no method, no path and no header, so a token in `Authorization` or a cookie is not written anywhere. Every command other than `serve` writes its answer to
standard output and its log to standard error. The HTTP, TLS and mail libraries the server sends notifications and calls GitHub with
are logged only from `warn` up, whatever `YW_LOG` says: at `debug` they describe the requests they make, and the address
of a request to a Telegram bot holds its token. No log line and no refusal at start quotes a token or a password.

## Notifications

### Agent questions

Open **Questions** at `/ui/questions` to see your active questions and answer one. The question and
its answer are saved as notes of the item, which yw does not publish to the tracker. Everyone in the
project, and every integration with a token of the project, can read them. If the machine that started
the run goes offline, the answer waits there. A question can offer answers to choose from. The page then takes one of them
or your own words for each question, and refuses a reply that leaves such a question open. Start with
`yw run --wait-for-answers <item>` for automatic pickup, or start `yw run watch <run>` in the same checkout after a pause.
A saved answer is final for that turn.

Browser alerts are optional for the current tab. Keep the tab open. Browser or operating system
limits on background tabs can delay delivery. For alerts when the browser is closed, configure
Telegram or email below, confirm the destination with `yw notify`, then enable each destination
separately under **Question alerts**. Existing channels start with question alerts off.
Each enabled provider receives the item number, up to 500 characters of your question and a link
to its card. Keep credentials and sensitive data out of questions and answers.

Use **Reply** on the exact message in the linked private Telegram chat or open the card. Plain chat
messages cannot answer a question. The bot says whether it saved a reply. It does not save one to a
question that is closed or that already has another answer. Email replies are not read. Follow the
link and sign in to the right project. Disabling a channel, changing its address or giving the server
another bot invalidates replies to earlier messages. Answer those questions on their cards.

The server reads the bot's messages only while a delivered question or a link waits, and reads only their
text. If the bot says nothing, check the card. The bot takes a reply in words also where a question offers answers.

The notifier checks for unanswered questions every 15 seconds. They share the hourly channel limit
with other alerts. A transient failure follows the normal retry schedule. Delivery can repeat if
the server stops between sending and recording a receipt. The card remains available even if a
provider rejects a notification.

### Messages and escalations

yw can tell a member through Slack, Telegram or email when something waits for them and none of their sessions has
shown it: a high or urgent message a member wrote to them (a request for a grant aside), an urgent message yw wrote
(a request to hand over an area, a tie between two claims, an escalation's message to its parties), and an escalation
they are an arbiter of. A message notifies once it has gone 10 minutes unseen; an escalation reaches its arbiters at
once. A notification goes no further than the project's slug, who wrote, the conversation's subject and a link to it;
never the message's body.

The server holds one Slack bot, one Telegram bot and one mail account for every project. Each member sets their own
channels in each project with `yw notify` (or the `yw_notify` tool) and confirms each with a code: Slack and email
get the code sent to them, and Telegram is linked by sending `/start <code>` to the bot. A member who asks for a kind
the server has no bot or account for is answered `channel_unavailable`. Configure only the channels you need; with
none, the server tells members only in their sessions, and its start says so in the log (*no notification channel is
configured*).

What each needs from you:

- **`YW_PUBLIC_URL`** is the address members open yw at in a browser: the scheme and the host (and a port, if any),
  with no path. It must be `https://`, or `http://` for `localhost`, `127.0.0.1` or `[::1]`. Each message notification links
  to a conversation below it (`<public url>/ui/inbox/<thread>#m-<message>`), so it must be the address of the pages, the
  one Caddy serves in the compose example (`https://<YW_HOST>`, with `:<YW_PORT>` when that is not 443), not the
  container's own.
- **Slack**: create a Slack app in your workspace with a bot user and the bot scope `chat:write`, install it to the
  workspace, and set `YW_SLACK_BOT_TOKEN` to its *Bot User OAuth Token*. Members give their Slack member id (in their
  Slack profile, *Copy member ID*, such as `U0ALICE01`). One bot serves one workspace: a member id from another
  workspace is not reached.
- **Telegram**: create a bot with [@BotFather](https://t.me/BotFather) (`/newbot`) and set `YW_TELEGRAM_BOT_TOKEN` and
  `YW_TELEGRAM_BOT_NAME` to the token and the username it gives you. The server reads the bot's messages by polling
  (`getUpdates`), while a link or a delivered question awaits a reply. The bot must have **no webhook** set. Telegram
  answers polling or a webhook, never both. If the bot had one, remove it with the Bot API's `deleteWebhook` before you
  start the server. Use a bot for this server alone, since a second program reading its messages takes them away from
  yw. Only a person's own chat with the bot can be linked; a code sent from a group is refused. When a chat is
  linked, yw also writes the member a message in yw naming the project, so a link they did not make shows in their
  inbox. A message sent to the bot 15 minutes or more before the server reads it gets no answer: no code it carries can
  still be valid.
- **Email**: an account on a mail server that may send as `YW_SMTP_FROM`. The server connects to
  `YW_SMTP_HOST`:`YW_SMTP_PORT`, protected by STARTTLS by default and refused if the server does not offer it, and
  logs in when `YW_SMTP_USERNAME` and `YW_SMTP_PASSWORD` are set. `YW_SMTP_SECURITY=none` is accepted only for a
  mail server on the same machine.

The server must reach `slack.com`, `api.telegram.org` and the mail server over the network. Each call waits at most 3
seconds to connect and 8 in all. A channel the server cannot set up at start (a sender that is not a mail address, for
example) stops it with status 2 and a sentence naming the channel, before the database is opened.

The sweep records what fell due every 30 seconds, and a sender sends it every 15 seconds. At most four messages go to
one member's channel in any hour; what falls due meanwhile waits and goes in the next one, which lists it. A channel
that fails for a while (a timeout, Slack or Telegram answering 429 or 5xx, the mail server answering 4xx) is tried again
after 1, 2, 4, 8 and 16 minutes, then given up. A channel that answers that the address itself is gone (a Slack member
not found, a Telegram chat that blocked the bot, a mail server refusing the recipient) is marked `broken` for its
member, who sees it in `yw notify` (a mail address in the web *Settings* too), and nothing more goes there until they
set it again. When Slack refuses the bot's token, or the mail server the login, the notification is given up and the log
has an `ERROR` naming the channel: renew the token or the password, and restart the server. A notification may arrive
twice if the server stops between sending it and recording that it did.

### Signing in by mail

On a server with the `YW_SMTP_*` settings and `YW_PUBLIC_URL`, the sign-in page takes a mail address beside a token, and
sends a link there that signs a browser in. `YW_MAIL_SIGN_IN=off` takes this away.

**Who it is for.** Only a member can turn it on, for themself: in the web *Settings*, under *Signing in by mail*, they
confirm an address with a code and allow links to it. Until then no link is sent, whatever is typed on the sign-in page.
The address an admin mailed an invitation to is not taken for this. The confirmed address is the member's `email`
channel too, so notifications go there as well.

**What a mailbox opens.** Whoever reads the mail of that address can sign in as the member: each reader of a shared
mailbox, for instance, and whoever runs the mail server. For an admin that is more than the pages: a browser
signed in as an admin can have a new token made, for the admin too. So keep an admin's mailbox, and a browser an admin
left open, as you keep their token.

**What ends it.**

| You want | Do this |
|---|---|
| No more links to an address | The member clears the box in *Settings*, or removes the address. A link on its way signs nobody in then. |
| A member signed out of every browser | Give them [a new token](#rotating-a-token). It removes their address too. Taking the permission back leaves open browsers signed in. |
| No links on the whole server | Set `YW_MAIL_SIGN_IN=off` and restart. Browsers that are signed in stay so. |

**Its limits.** A link works once and for 15 minutes, and a restart of the server ends it. One address gets a link a
minute at most, and after five in an hour the next only once no link there works any more: 15 minutes after the last, or
as soon as somebody signed in with one. One client address may ask five times in a row, then once every two minutes.
That needs the visitor's address: behind a proxy, set `YW_TRUST_PROXY` and `YW_TRUSTED_PROXIES`, or all visitors share
the five.

**What you can see.** The page says the same for every address, so that nobody learns who is a member. The log has a
`WARN` *a link to sign in was not sent* with the `reason` when the mail server refused the mail, or did not take it
three times within a minute. A `WARN` *a link to sign in may not have been sent* says that the mail server had the whole
mail and did not answer in time: the mail is not sent again, and its link works if it arrives. The log names no address.
A request for an address that signs nobody in leaves nothing in it.

## GitHub tokens of members

yw acts on GitHub in a member's own name, with the token the member stores with `yw tracker token set`. The server
keeps the tokens in its database, each encrypted (XChaCha20-Poly1305) under the key in `YW_TOKEN_KEY_FILE` and bound
to its project and member, so a row copied to another member does not open. Without the variable the server keeps no
token, and the token routes answer `409 tracker_off`, saying so. A GitHub App is not supported as an identity: every
token is a person's.

A token is checked with GitHub when it is stored, at the address in `YW_GITHUB_API_URL`, and every call yw makes in a
member's name goes there with that member's token. A GitHub address that is not an `http://` or `https://` URL is
refused at start, and the server exits `2` naming `YW_GITHUB_API_URL`. yw follows no redirect. Each token has its own
pacing and its own limits (see [Writing to GitHub](#writing-to-github) and [Reading from GitHub](#reading-from-github)).

### Whose token makes a call

What yw writes to GitHub appears under the member whose change caused it: the issue opened by the member who claimed an
item, the comment and the close of the member who gave its evidence, the board row of the member whose change moved it.
An issue yw opens is assigned to the login it is opened under. Three kinds of call have no such member and use the token
of the project's `reader`, the member the `[tracker]` table names: every read, the commit statuses the forge writes, and
the writes no member's change caused (a stale claim the server released, a claim a merge completed, a board row put back
after someone moved it by hand).

A member with no usable token is never covered by the reader's: their writes wait as `waiting_for_token` until they
store one. A reader with no usable token stops the ingest and the forge (see [Reading from GitHub](#reading-from-github)).

A token belongs to one member. `yw tracker token set` is refused with `token_login_taken` when another member of the
project stores a token of the same GitHub login or is recorded with it (the refusal names the login; a login is recorded with `--github` when a member is added), and with `token_login_mismatch` when the token's login differs
from the login recorded for the member (`yw admin member add <handle> --name <name> --github <login>` records one; a member
with none recorded gets the token's login).

### What a token needs

| Kind | What it needs |
|---|---|
| A classic token | The `repo` and `project` scopes. `read:project` is not `project`. `yw tracker token set` reads the scopes GitHub reports and refuses a token that lacks either, naming it and `gh auth refresh -s project`. |
| A fine-grained token | On each tracked repository: Issues read and write, Pull requests read, Contents read, Deployments read, Actions read, Commit statuses read and write, and Metadata read; on the organisation that owns the board: Projects read and write. |

GitHub reports no scopes for a fine-grained token, so yw cannot check one when it is stored: a missing permission shows
when GitHub refuses a call (below). `yw tracker token set --from-gh` takes the token the GitHub command line is signed in
with (`gh auth token`). That sign-in carries `repo` and not `project`, so the first `set --from-gh` is refused until
the member runs `gh auth refresh -s project`.

When GitHub refuses a stored token (`401`), or answers that the token is not accessible for what yw asked (a missing
permission), yw marks the token refused, tells its member once, in a `high` message, to store it again, and does
nothing more in that member's name: their writes wait as `waiting_for_token`, spending no attempt, until they store a
new token. `yw tracker token status --all` (admins) shows where every member's token stands, and a member sees their own
with `yw tracker token status`.

A member who deletes their token (`yw tracker token clear`) or stores another takes the old one out of use, also for a
pass that is running: yw looks whether the token is still the one stored before it makes each write, and before each
step of the reader's passes. What has already begun ends under the old token: the write being made, and the reads of
the step being run. The writes left wait for a token, or are made under the new one at the next pass.

Removing a member deletes their token; their writes still waiting end `blocked` (`member_removed`), and an admin's
`yw tracker retry` makes one under the admin's own token. An issue label attestation stays with its author. An issue or
a comment that GitHub can have made already is looked for first, also under the tracker login of each member it belonged
to and who left. When yw had no login for such a member as it removed them, look on GitHub yourself before you retry.

### The key file

Make the key once, on the host the server runs on, in a directory that is neither the data directory nor the snapshot
directory. With the compose example, run this in the directory of `compose.yml`:

```sh
mkdir -p secrets
head -c 32 /dev/urandom > secrets/token.key
chmod 400 secrets/token.key
```

The key is exactly 32 random bytes, and the server refuses to start, with status 2 and a sentence naming the file, when
the file cannot be read, holds another number of bytes, or can be read or written by its group or by others (mode
`0400` and `0600` pass):

```
yw-server: the token key file /run/secrets/yw-token.key named by YW_TOKEN_KEY_FILE holds 31 bytes; a token key is exactly 32 bytes, such as head -c 32 /dev/urandom writes.
```

A snapshot holds the tokens only as ciphertext, so the key stays off every repository, off every snapshot and off every
copy made of the data directory or the snapshots: a key beside the backup opens it. Keep a copy where you keep the
host's other secrets. When the server keeps tokens it logs at start `members' GitHub tokens are kept` with the key's id
(the first 8 bytes of its SHA-256, in hex), never the key; every stored token carries the id of the key it was sealed
with.

With the compose example, make the file belong to the user the container runs as, which is the only one `0400` lets
read it, mount it into the `yw` service, and name the mounted path in `.env`, which the service reads:

```sh
sudo chown 65532:65532 secrets/token.key
```

```yaml
    volumes:
      - ./data:/data
      - ./snapshots:/snapshots
      - ./secrets/token.key:/run/secrets/yw-token.key:ro
```

```
YW_TOKEN_KEY_FILE=/run/secrets/yw-token.key
```

A token sealed under another key, after the key file changed or was lost, cannot be read. yw then does nothing in that
member's name, tells them once to set their token again, and `yw tracker token status` says `set_again`; nothing else
fails. A new key therefore means that every member stores their token again. A database restored with its own key file
reads its tokens as before.

## Turning the tracker on

A project whose settings hold a `[tracker]` table writes its items to a GitHub board and reads GitHub back; a project
without the table writes nothing, reads nothing and publishes nothing, whatever else is set up. The settings are an
admin's, applied with `yw admin settings apply`. Before applying them:

1. The server has its key file, and the admin and the member named as the `reader` have stored their tokens
   (`yw tracker token status --all` shows each `usable`). Applying the table reads the board with the admin's own
   token and checks the reader's: without them the settings are refused with `tracker_token_missing`, naming the member.
2. The settings list the project's repositories under `[[repos]]`, each with its GitHub `remote`: `[tracker]` names
   repositories by the ones the project lists.
3. The board exists, in the columns and fields the table names.

An example over the repository `acme/widgets`, whose board is the organisation's board 1:

```toml
[[repos]]
id = "widgets"
remote = "https://github.com/acme/widgets.git"

[[repos.areas]]
name = "billing"
paths = ["packages/billing/**"]

[lists]
modules = ["billing", "search"]
environments = ["production", "staging"]
work_types = ["code", "infra"]

[tracker]
kind = "github"
repos = ["acme/widgets"]
default_repo = "acme/widgets"
reader = "alice"

[tracker.board]
owner = "acme"
number = 1
owner_type = "organization"

[tracker.publish]
when = "claimed_or_severity"
min_severity = "S3"

[tracker.columns]
published = "Todo"
claimed = "In progress"
in_review = "Code review"
ready_for_qa = "Ready for QA"

[tracker.fields]
severity = "Severity"
module = "Module"
environment = "Environment"
work_type = "Work type"

[tracker.close]
on = "completion"
```

Run it as an admin, in your own shell, in a checkout of the project (`.yw.toml` names the server and the project; every `yw` command below runs the same way):

```sh
yw admin settings apply settings.toml
```

yw answers `The settings are applied.`

The keys, their types and defaults are in the API reference ([Settings](api.md#settings)). What they decide:

- **`[tracker]`** names the board (`[tracker.board]`: its owner, its number and whether the owner is an `organization`
  or a `user`), the repositories issues are opened in (`repos`, and `default_repo` for an item that names none of them)
  and the `reader`.
- **`[tracker.publish]`** decides when an item gets its issue. With `claimed_or_severity` an item is published when it is
  claimed or is at a claimed stage, and when it has a severity of `min_severity` or worse (`S3` unless given; `S1` is the worst);
  with `always` every item is published as it is created. A member may also publish one item at once (`yw publish`,
  `yw new --publish`). Saving a table for the first time, or one that changes `[tracker.publish]`, files the issue of
  each item that is not closed and has no reference, when the new rule publishes it, in the name of the admin who applied it; changing the
  rule back unpublishes nothing.
- **`[tracker.columns]`** maps the stages `published` (an open, published item), `claimed`, `in_review` and
  `ready_for_qa` to the names of the board's Status column. A stage left out leaves the row where it is. No column is
  `Done`: yw never writes it, and the board's own automation moves a closed issue's row there.
- **`[tracker.fields]`** maps an item's `severity`, `module`, `environment` and `work_type` to the board's fields of the
  names you give. A field left out is not written.
- **`[tracker.close]`** decides when an issue closes. With `completion` an item's issue closes when its claim completes,
  and when evidence is given; with `evidence` only evidence closes it, so a project whose merges complete claims before
  anyone has checked the work keeps each issue open until its evidence comes. Dropping an item closes its issue as not
  planned under either.
- **`[lists]`**, a table of the settings' own and not of `[tracker]`, names what an item's `module`, `environment` and
  `work_type` may be: each name 1 to 40 lowercase letters, digits or dashes, once in its list. A list left out means
  that field cannot be set. Each name of a list a `[tracker.fields]` entry maps must be an option of that board field.

Before it saves a changed `[tracker]` table, yw reads the board and refuses the settings, saving nothing, when the board
lacks what the table names. The refusal names it:

```
yw: The board has no field 'Environment', so the settings were not saved; its fields are Status, Severity, Module.
```

Applying the same table again reads no board. When the settings are saved, the ingest's first pass
adopts every row of the board as it stands, writing none of them back, and the worker publishes the items the rule says
to publish, a pass at a time (see [Writing to GitHub](#writing-to-github)). `yw tracker status` shows where it stands:

```
Writes to GitHub, by state:
  done: 7
  queued: 1
The forge pass has not run yet.
The ingest pass last ended at 2026-12-14 10:58:43.662888 +00:00:00.
The worker pass last ended at 2026-12-14 10:58:49.698248 +00:00:00.
alice's token wrote to GitHub 7 times in the last hour, of the 400 it may.
```

### Moving a project from an importer to the tracker

A project fed by an importer (a job that sends its tracker's issues to `PUT /v1/items`, with a token of the `importer`
role) switches in the order below. Its items keep their references and their claims: the ingest finds an item by its
reference, so an issue the importer already brought in is not made twice.

1. Have every member store their token, and check them: `yw tracker token status --all`.
2. Apply the `[tracker]` table. From then on `PUT /v1/items` is refused with `409 tracker_owns_items`, and the routes an
   outside forge job reports pull requests through with `409 tracker_owns_forge` (see [The forge](#the-forge)), each
   changing nothing. Stop both jobs.
3. Wait for the first ingest pass; `yw tracker status` says `The ingest pass last ended at …` when it is over. It reads every open issue and those closed in the last 30 days, completes the items of
   the closed ones, makes an item of each open issue yw has none for, and adopts each board row as it stands.
4. Remove the importer's member (`yw admin member remove <handle>`). A member of the role `importer` that stops calling
   makes the brief and the Now screen report a silent integration.

## Writing to GitHub

A project whose settings hold a `tracker` table writes its items to GitHub; the routes and states are in the API
reference (*Publishing to the tracker*). Only an issue a member's own request opens is written while they wait. Every
other write — the issues still to open, board rows, comments, the close of a done item — is queued in the project's
database with the change that calls for it, and the server's tracker worker makes it, every 30 seconds, for each
project that has a `tracker` table. A project without one is passed over.

The worker keeps to GitHub's limits on its own, token by token:

- At most 40 writes a pass for each project, the members' tokens taken in turn, so one member's queue does not hold
  the others back.
- At least 1.5 seconds between two writes under one token, and at most 400 writes an hour under it.
- A token GitHub reports fewer than 500 GraphQL points left for writes no more until a later pass.
- When GitHub says a token's allowance is spent, or a secondary limit is hit, the token rests until GitHub says it
  renews, at least 2 minutes for a secondary limit. The write spends no attempt.
- A write that fails for now (`5xx`, no answer) is tried again after 30 seconds, then 1, 2 and 4 minutes; after the
  fifth attempt it is `failed`. One GitHub refuses is `blocked` at once.

A pass holds its project for 15 minutes at most, recorded in the database, so a second server on the same file never
passes over it at once; a hold that lapses (the server stopped mid-pass) is taken by the next pass. A write the server
was making when it stopped is looked for on GitHub, by the marker yw puts in each issue and comment, before it is made
again, so a restart opens no second issue and posts no second comment.

Each write is in one of nine states, which `yw tracker status` counts:

| State | Meaning |
|---|---|
| `queued` | Waits for the worker. |
| `held` | A member's own request is making the write while it waits (opening an issue at a claim). |
| `running` | The worker is making it. |
| `waiting_for_token` | Its author has no token GitHub takes; it runs once they store one. |
| `unknown` | It may or may not have landed; the worker looks for it on GitHub before it writes again. |
| `done` | Made. |
| `blocked` | Never to be made: GitHub refused it for good (an option the board lacks, a number that names a pull request), or its author left the project. Its author or an admin retries or cancels it. |
| `failed` | Given up after its fifth attempt. Its author or an admin retries or cancels it. |
| `cancelled` | Never to be made: a later write took its place, or its author or an admin cancelled it. |

`yw tracker status` (any member) shows how many writes are in each state, the tokens resting and until when, when the
last passes ended, and each blocked or failed write with its id and reason; `--json` gives the same as
`GET /v1/tracker/status`. Its author answers such a write once the cause is gone (an option added to the
board, access given to the token), and an admin answers anyone's:

```sh
yw tracker retry 17    # queue it again, every attempt back
yw tracker cancel 17   # drop it; it is never made
```

GitHub can have made a write whose answer never came. So a comment or an issue that is tried again is looked for on
GitHub first, and it is written only when it is not there.

An admin can retry a departed member's writes under the admin's own token except for issue label attestations. A write
`waiting_for_token` needs no admin: it is made at the first pass after its member stores a token GitHub takes
(`yw tracker token set`). Agents see the same through the `yw_tracker` tool.

## Reading from GitHub

A project with a `tracker` table also reads GitHub: the server's tracker ingest passes over each such project every
60 seconds and brings in what people did there. Every read is made with the own token (`yw tracker token set`) of the
member the table names as its `reader`, and every change it brings in is recorded in one short transaction per item, after the reads
it needs. What it reads, in this order, each repository in turn:

- **Issues** updated since the last pass, read again from 5 minutes before it, so an update GitHub was slow to list
  is not missed. An issue already known by its reference has its open or closed state brought in, whatever made the
  item. A close completes the claim on it and tells its holder; a reopen lets the item be claimed again. An issue
  whose body carries the marker yw writes into the issues it opens becomes that item's issue, and makes no second
  item, when it was opened under the GitHub login of a token a member of the project stores, in the repository that
  item's issue is opened in; the same marker in an issue anyone else opened, or in another repository, counts for
  nothing. Any other new open issue becomes an item with `source` `tracker`: its title is
  the issue's first 200 characters on one line, its summary the body, and nothing checks it against similar items. A body
  over 8,000 characters is cut and ends saying the full text is on the issue. The item is created by the member whose
  GitHub login opened the issue, or, opened by someone who is no member, by the reader, keeping that login as `tracker_author`. A pull request in the listing is
  passed over.
- **Comments** made since the last pass, each once: it becomes a note by the member whose GitHub login it was written
  under, or, written by someone who is no member, a note by the reader that keeps that login. A comment over 2,000
  characters is cut and ends saying the full text is on the issue. yw's own comments, and comments on pull requests,
  are passed over.
- **The board's rows.** A row yw has never seen is taken as it stands: its values fill the fields its item lacks,
  and a value that names nothing the project lists becomes a note instead. A claimed item whose row is in the
  `ready_for_qa` column moves to that stage. A row someone later moved out of the column yw wrote is put back, through
  a write the worker makes, and the member who moved it is told once a pass that the board follows yw and that
  `yw stage` moves the work. A row is never put back when its issue is closed, when it is in a column the `columns`
  table does not map (`Done`, the board's own), or when a write of its fields is still waiting.
- **Merge commits** of the pull requests yw heard were merged, kept for every item the pull request delivered. One read
  serves them all; a pull request GitHub first shows as not merged is read again for the next of its items, and its
  merge commit is then kept for the earlier ones too.
- **Deployments** and their statuses. A deployment that succeeded is the newest of its environment until another
  succeeds there. For each, yw asks GitHub once whether its commit contains each commit a hold waits for there and
  each merge commit not seen there yet, keeps every answer, and lifts the holds it meets: a hold until a commit is
  deployed to that environment, and a hold until another item's work is deployed there, once every merged pull
  request of that item reached it. The statuses of a deployment are read for a day at most.

The first pass over a project reads every open issue and those closed in the last 30 days, completing the items of
the closed ones, and makes no note of a comment written before it. It writes no board row back.

A pass reads only while the reader's token has 1,000 or more of both GitHub allowances (REST and GraphQL) left. Below
that, it stops before its next step, records where, and the next pass after GitHub renews the allowance starts
there. A listing of issues, comments, deployments or a deployment's statuses, and a pull request's merge commit, is
asked for again with the tag GitHub gave it, so an unchanged one costs nothing. A pass holds its project for 15 minutes at most, as the worker does.

When the reader has left the project, has stored no token, or has one GitHub no longer takes, a pass stops before any
call, or before its next step when that happens while it runs; what it read by then is kept. The reader and every
admin get one message while it lasts, saying the reader sets a token with `yw tracker token set`; the next pass that
reads ends it, and another outage sends another message.

### The forge

The same project's pull requests are read by the forge, which passes over each project with a `tracker` table every 2
minutes under the same reader's token, allowance and hold rules. For each repository of the table it takes six steps:

- **`pulls <repo>`** lists the pull requests by their last change, newest first, and stops at the first one changed
  more than 10 minutes before the newest change the last listing read; that time is kept, by repository, and `yw
  tracker status` shows it. The first listing of a repository reads only its open pull requests, so years of closed
  ones are not read.
- **`reviews <repo>`** reads by itself each pull request a claim in review waits for, and each open one a member
  wrote, asked again with the tag GitHub gave it so an unchanged one costs nothing. This read says whether it merges
  cleanly; the answer is recorded when it changed from the one recorded last, and an answer GitHub has not worked out
  yet changes nothing. It is forgotten once the pull request ends, so one that is reopened and still conflicts is told
  again. A pull request recorded on a claim after its merge or close was recorded is read without the tag,
  so that this pass settles the claim.
- **`proposals <repo>`** records an open pull request on the claims whose work it proposes, so that nobody has to run `yw
  claim review`: the claims its author holds, by their GitHub login, on the very branch it is opened from. When no claim
  is on that branch, a number can say which one is meant: that of an item or its issue at the start of the branch or of a
  part of it (`42-rates`, `bob/42-rates`), or that of an issue of the same repository in the title (`#42`). Nothing is
  recorded by a number that fits several claims, by one in a branch that another open item goes by as well, and on a claim
  that a run owns or whose work is on another branch of the repository than the default one. A draft is recorded once it is
  ready for review. It is done once while the pull request stays open, so a holder who takes it back
  is left alone. A pull request from a fork, from the repository's default branch or from one of its protected branches is
  not recorded: it may hold the work of many. While GitHub does not say which branch is the default one, nothing is
  recorded, and the next pass asks again. The next pass also records what this one could not, as when the claim changed
  meanwhile.

  A claim that has branches in several repositories expects a pull request for each. The merge of its last recorded pull
  request completes the claim, once every repository has had one. A repository the claim gets a branch in later counts
  too. When a pull request was closed, or merged into a branch that delivers nothing, while others of the claim were open,
  the merges of those do not complete the claim until its holder records the next one. On a claim in review already, a
  further pull request is recorded beside the others. Where the holder recorded one, more follow as they said (`--more`).
- **`statuses <repo>`** writes, on the head commit of each open pull request a member opened (a member with a GitHub
  login), the commit status `GET /v1/pr-status` would answer for the repository and the pull request's base — only
  where the repository's `pr_status.enabled` is on. A status is written once per change of its state or description,
  never twice the same. A status yw no longer stands behind (the repository turned `pr_status` off, its `context`
  changed, or the author left the project) is taken back: a head whose last status was a failure gets one success,
  `no longer checked by <context>`, and is then forgotten, so nothing yw wrote holds a pull request back.
- **`footprints <repo>`** compares each branch a live claim records in the repository with its base — the base of the
  open pull request from the repository's own branch of that name, else the repository's default branch — and records
  what it changes as the footprint of every claim on the branch, as `PUT /v1/items/{id}/footprint` records it: the
  paths, a rename by both its paths, and the merge base. Claims on one branch and base share one comparison. It is asked
  again with the tag GitHub gave it, so an unchanged branch costs nothing and records nothing, except when a claim on
  the branch has no footprint of it: it is then asked without the tag, and every claim on the branch gets the footprint.
  A branch that a pull request merged into that base, and that no open one proposes again, is first asked which commit it
  stands at. While that is the commit that was merged, its work is in the base: it is not compared, and no claim on it
  keeps a footprint of it, so nobody is told of collisions over work already in. New commits on the branch are measured
  again. When GitHub does not say where the branch stands, the next pass asks again. A branch GitHub no longer has keeps
  its last footprint until the claim ends, merged or not, since it may have held more than was merged; a merge that
  delivers still drops it from the claims that recorded the pull request.
- **`holds <repo>`** ends each slot hold taken `until_run`, once the latest run of its workflow for its commit has
  completed, as `POST /v1/slots/{name}/run-finished` ends it. The commit a hold names, short or full, is resolved once,
  in the first repository of the table that holds it, and only that repository is asked for its runs. A workflow is
  matched by its file (`deploy.yml`, or its path); by its display name only when no file matches and one workflow
  carries the name. A run that never appears leaves the hold to its expiry.

Commit statuses are written under the reader's token, and each counts against GitHub's limit on content created,
which the worker's writes under that token spend too. One ledger counts every write a token makes: a pass writes at
most 20 statuses, over every repository, and none while the reader's token has made 400 writes in the last hour,
whatever made them; the rest wait for a later pass. The worker holds its own writes to the same 400.

A merge or a close is reported once to each claim that records the pull request, however many passes see it, as `POST
/v1/prs/merged` and `POST /v1/prs/closed` report it: a merge completes a claim waiting for it or moves it on, and a
close sends it back to work. A claim that records a pull request already merged or closed is settled the same way by the
next pass. A merge carries the paths its pull request changed, at most 3000, a rename by both its paths, and names its
branch only when that branch is in the pull request's own repository. A read GitHub did not answer is named in the
status and read again at the next pass.

While a project has a `tracker` table the forge is the only source of these facts: an outside job that reports merges,
closes, mergeability, statuses or footprints through `POST /v1/prs/merged`, `POST /v1/prs/closed`,
`POST /v1/prs/state`, `GET /v1/pr-status`, `PUT /v1/items/{id}/footprint` or `POST /v1/slots/{name}/run-finished` is
answered `409 tracker_owns_forge` and changes nothing, so stop it once the table is in place. A project without the
table keeps those routes as they were.

`yw tracker status` shows, beside the writes, when the ingest and the forge last ended and, when one stopped early, why
and where its next pass starts, what it could not read, how far the forge has read each repository, how many writes
each member's token made in the last hour, and the commit statuses written in the last hour; `--json` gives the same
as `GET /v1/tracker/status`.

## Client versions

Every `yw` client names its version in its `User-Agent` (`yw/0.4.2`). Two settings decide what the server does with
it:

- **`YW_LATEST_CLIENT`** is the release the team should run. At the start of an agent's session, at most once a day
  and in the background, each client asks `GET /v1/version`; when this release is newer than its own, it says so in the
  session's brief (`[YW] update yw: 0.4.1 → 0.4.2`) and installs it the way `yw self-update` does, checked
  against the release key built into it. On Windows the background only tells, since a download there would hold
  the hook that started the sync; the person runs `yw self-update`. A client that cannot install it (a directory
  its user cannot write to, a build without a release key) keeps running and keeps saying so.
- **`YW_MIN_CLIENT`** is the oldest client served. An older one is answered `426 client_too_old` with a sentence saying
  how to update, under the name the client was started as: `dibs self-update` for a client that reports itself as
  `dibs`, `yw self-update` otherwise. Its hooks read that as a server that cannot be reached: no decision, one warning a
  minute, and every edit goes through, so an old client never stops anyone's work; it is simply no longer coordinated.
  Its daily check still works, because `GET /v1/version` is never refused.

The order of an upgrade:

1. Upgrade the server first; it serves the clients it served before.
2. Once the new release's client binaries are published, set `YW_LATEST_CLIENT` to it and restart the server. The
   clients update themselves over the following day, as each person starts a session.
3. Raise `YW_MIN_CLIENT` only after `YW_LATEST_CLIENT` has been out for a week, so that a laptop that was closed for
   a few days has had its chance to update.

`yw` also checks that the project's plugin is not newer than the binary (the plugin's `min_binary`): a plugin that
auto-updated ahead of the binary prints the update hint once per session and its hooks still exit 0.

**Release notes for the first release.** The plugin's tool server now starts as `yw mcp --host <host>` and its hooks
include the end of a turn (`stop`), which a binary older than that release does not know: its tool server would not
start and the end of every turn would show a notice. The release raises the plugin's `min_binary` to itself, so a
plugin that updates ahead of its binary says so once per session; until then the two are released together.

## The release signing key

The client binaries are not code-signed, so `yw self-update` takes their origin from a signature instead: each
release carries `SHA256SUMS.minisig`, a [minisign](https://jedisct1.github.io/minisign/) signature of its `SHA256SUMS`
made with the project's ed25519 release key. The public half is `keys/release.pub`, compiled into every binary; the
secret half is the repository secret `YW_RELEASE_SIGNING_KEY`, or `DIBS_RELEASE_SIGNING_KEY` when that one is not
set, which the release workflow signs with. The release
workflow also writes the public key into the released `install.sh`, which checks the same signature when minisign is
installed on the machine and says it checked the checksum only when it is not. A build whose
`keys/release.pub` holds the placeholder instead of a key refuses every update and points to the install script, and
the release workflow refuses to publish a release whose signature does not verify against `keys/release.pub`.

[CONTRIBUTING.md](../CONTRIBUTING.md#release-signing) has the steps to make the key and to replace it.

## Commands

```text
yw-server [serve]                                  serve until SIGTERM or Ctrl-C (the default)
yw-server admin init --project <slug> --admin <handle> --name <name> [--login <login>]
yw-server admin member add <handle> --project <slug> --name <name> [--github <login>] [--role admin|member|importer]
yw-server admin member remove <handle> --project <slug>
yw-server admin token rotate <project> <handle>
yw-server admin thread delete <id> --project <slug>
yw-server admin project export <slug> --to <file> [--moved-to <url>]
yw-server admin project import <file> [--as <slug>] [--source-key <file>]
yw-server admin project reopen <slug>
yw-server admin project set <slug> [--name <name>] [--colour <colour>]
yw-server admin project delete <slug> [--now]
yw-server admin project keep <slug>
yw-server admin snapshot
yw-server restore <snapshot> --to <database>
yw-server migrate
```

`--github` is another name of `--login`: the member's login in the outside tracker, which an integration maps to them.
`admin project export`, `import` and `reopen` move a project between two servers (see
[Moving a project to another server](#moving-a-project-to-another-server)). `set`, `delete` and `keep` are described
under [Projects](#projects); `set` takes `--name`, `--colour` or both.

The commands that issue a token (`admin init`, `admin member add`, `admin token rotate`) print the token alone on
standard output and a sentence about it on standard error, so `token=$(… 2>/dev/null)` captures exactly the token. The
token is shown once; the server keeps only a hash. Exit status: 0 done, 1 refused or failed, 2 configuration refused.

Members can also be added, and their tokens rotated, with `yw admin member add` and `yw admin token rotate` from a
client signed in as an admin, and `yw admin project new` makes a project where the server lets admins do so. At a
terminal they print the sentence with the token on the line after it; into a pipe or a file (and without `--json`) they
keep to the contract above, the token alone on standard output and the sentence on standard error, so an admin replaces
their own token with `yw admin token rotate <your-handle> | yw login`. Pipe only your own token into your login: another
member's would sign you in as them. If the login half fails after the rotation, the new token is lost and the old one is
revoked already: rotate again on the server, `yw-server admin token rotate <project> <handle>`. A token that cannot be
written (the pipe closed early) is reported on standard error with exit status 1, and is just as lost. `--role` is
`member` by default; `importer` makes the token of an integration worker that feeds the project's items from an outside
tracker (`PUT /v1/items`): it may read members, items, the event log and the ready list, and nothing else — no claim, no
conversation. `yw admin invite` prints its link in the same way.

## Members joining and leaving

A person joins with an invitation, and their token is shown to nobody but them. An integration, or a person whose
browser does not reach the server, is added by an admin, who then hands the token over.

### Invite a person

An admin presses *Invite…* on the project's page (`/ui/project`; the project's name at the top of the left panel leads
there), or runs in a checkout of the project:

```sh
yw admin invite
```

```
Invitation #1798637625005478 lets one person join the project widgets as a member until 2027-01-06 13:33 UTC. The link is shown only this once; give it to nobody but them.
https://yw.example.com/ui/join#yw_<secret>
```

The person opens the link in a browser, chooses a handle and a name, and is a member. The page signs the browser in and
shows them their token once, for `yw login` on their machines. Nobody joins from the terminal.

- **One link, one person.** The link works once, for 7 days. Whoever opens it first can join, so give it only to the
  person it is for. The part after `#` is the secret: a browser sends it to no server on its own, so it stands in no
  request log. A browser may keep the whole link in its list of visited pages, where it is of no use once the person
  joined. The server keeps its hash alone, so a lost link cannot be shown again: withdraw it and make another.
- **An admin at once.** `yw admin invite --role admin`, or *Admin* in the form, makes whoever joins an admin.
- **By mail.** On a server with the `YW_SMTP_*` settings, `--email bob@example.com` (*Mail the link to* in the form)
  sends the link there too. Others may read that mail before the person does, so hand an admin's link over another way.
  The answer says whether the mail server took the mail, and shows the link either way; yw does not send it again later.
  A mail server that takes longer than a request may last counts as one that did not answer: the mail may arrive all
  the same.
  A project mails 20 invitations an hour at most.
- **Which there are.** The page lists the open ones. `yw admin invite list` also lists those that ended in the last 30
  days. `yw admin invite withdraw <number>` or *Withdraw* takes one back. A project has 50 open ones at most.
- **Invitations end with their admin.** The open invitations of an admin are withdrawn when the admin is
  removed or loses that role, and when their token is rotated or revoked.
- **A link that does not work** says the same whether it was used, withdrawn, too old or never made, and each try counts
  as a failed sign-in of that address. Make a new one.
- **Somebody is signed in in that browser already.** The page names them and signs them out only when the person says so.
  What they typed in that tab and did not send is forgotten then.
- **The GitHub login** of whoever joins is not asked for: anybody could type another's. yw learns it from the GitHub
  token the member stores with `yw tracker token set`.
- **The answer did not come.** The page asks again by itself, and nobody joins twice. A person who closed the
  page before they saw their token is a member already: [rotate their token](#rotating-a-token).

### Add a member without an invitation

`yw admin member add <handle> --name <name> [--github <login>] [--role member|admin|importer]` (from a client signed in
as an admin) or `yw-server admin member add` (on the server) prints the new member's token once. Hand it over through a
password manager, never chat or email. The member stores it with `yw login`, in the credentials file readable by them
alone (`0600` on macOS and Linux, an access list granting only them on Windows), or with `yw login --keychain` in the
operating system's credential store. *Add an integration…* on the project's page does it for an `importer`. The handles
`yw` and `dibs` are taken: what yw writes itself goes by them. A GitHub login belongs to one member at a time, whatever
its case (`login_taken`).

### Change a role

`yw admin member role <handle> admin` makes a member an admin, and `yw admin member role <handle> member` makes an admin
a member. The menu beside the person on the project's page does the same. The new role holds from their next request on,
with the token they have. A project always has an admin: the only one cannot become a member, and the operator cannot
remove them either before there is another
(`yw-server admin member add <handle> --project <slug> --name <name> --role admin`). An integration keeps its role.

### Remove a member

`yw admin member remove <handle>` (or `yw-server admin member remove <handle> --project <slug>`, or *Remove…* on the
project's page, which first says what they hold) does all of this in one transaction, so it happens whole or not at all:

- every token of the member is revoked and every browser session of theirs ends; their machines answer
  `yw login` from then on, and their hooks fall silent with one warning;
- each of their claims is released and its item is open again (`force_released`, naming the admin, or `null` for the
  operator);
- each hold of theirs on a slot ends, their places in slot queues and the offers to them go, and a freed slot is offered
  to the next member waiting (`slot_force_released`, cause `member_removed`);
- each hold of their worktree pools ends (`worktree_released`, cause `member_removed`);
- what their managed runs did, step by step, what was said to those runs, with the pictures, what they changed, what they
  took, the sessions of their agents, what they were started with, how their open pull requests differed from what they
  knew, and each story of a change that only the member could read, with its pictures, is deleted: nobody else may read
  it. Where each run stood, why it stopped and on which machine it was stay;
- what they asked of their machines in the browser is deleted, and their machines no longer count as listening;
- the texts they saved for themself, the notes they wrote about their runs, the names they gave to sessions of those
  runs and the record of the steps they took to their first run are deleted; the names they gave their runs stay, as
  every member read them;
- the invitations they made that nobody used yet are withdrawn;
- they are marked removed (`member_removed`) and leave `GET /v1/members`;
- yw tells the project, in one message from yw addressed to everyone, what was released (the first 20 of each
  kind by name, then how many more, however much they held).

A request of theirs that was signed in before the removal is decided before it or refused after it: every request
checks, in its own transaction, that its member is still in the project.

Their messages, and every record that names them, stay; their handle stays taken. An admin cannot remove themself;
another admin can, and the operator can while the project has another admin. A member removed by mistake is added again
under another handle.

### Rotating a token

Rotate on an event: someone leaves, a token leaks, a laptop is lost. Tokens have no expiry.

```sh
docker compose exec yw /yw-server admin token rotate widgets bob
```

This revokes every token of the member, ends the browser sessions those tokens opened, unlinks the member's notification
channels, forgets what was asked of the member's machines on the Kanban screen, withdraws the invitations they made that
nobody used yet, and prints one new token. An admin does the same for another member with *New token…* on the project's
page, and with `yw admin token rotate`. The member signs in again with `yw login`, confirms each channel again with `yw
notify` and starts `yw run listen` again. The channels go because whoever held an old token could have linked a chat of
their own, and a linked chat can answer the member's questions. The invitations go because whoever held an admin's token
could have made themself another way in. The requests go because whoever held it could have asked for a run that no
machine took yet. A run that began already goes on: the member stops it with `yw run stop`. A change that a machine made
to its `run.toml` stays too: the member reads that file and `pull_request.md` beside it on every machine that listened,
and takes back what they did not ask for. A member whose computer was lost reads the same under *A computer was lost or
stolen…* in the web *Settings*, with the command for them. Revoking one token by its prefix does the same to the
channels, the invitations and the requests of its member.

## Projects

Each project of a server has people, items, settings and tokens of its own, and nothing of one is seen from another. Its
slug is what `.yw.toml`, the commands and the addresses call it, and it never changes. Its page is `/ui/project`.

### Make a project

On the server, `admin init` makes a project with its first admin and prints their token (see
[Deploying with the compose example](#deploying-with-the-compose-example)). With `YW_NEW_PROJECTS=admins` the admin of
any project here makes another one too: with *New project…* on the project's page, or in a checkout of a project they
administer:

```sh
yw admin project new globex --name "Globex"
```

```
Made the project globex on https://yw.example.com with you as its admin. Your token for it is shown only this once; sign in with it by yw login --server https://yw.example.com.
yw_<token>
```

The admin who makes the project is its first admin, with the handle, the name and the GitHub login they have here. Their
token for it is a separate one. Run `yw login` in a checkout whose `.yw.toml` names the new project. A browser is in one
project at a time: *Open its board* on the page signs it out of the one it was in.

On a server that several teams share, leave the variable as it is, unless any of their admins may add projects that you
then have to run and back up.

### Name and colour

People see a project by its slug until it has a name. An admin sets the name, and the colour that marks it, on the
project's page or with `yw admin project set --name "Widgets shop" --colour green`; the operator does it with
`yw-server admin project set widgets --name "Widgets shop"`. A name has 60 characters at most, and an empty one takes it
away. Every open page shows the new name at once.

### Delete a project

Deleting takes 7 days, so that a mistake can be taken back. An admin begins it on the project's page (*Delete this
project…*, then the slug, typed), or the operator does. Run this in the directory of `compose.yml`:

```sh
docker compose exec yw /yw-server admin project delete widgets
```

```
The project 'widgets' is to be deleted, with 2 people and 2 items in it. On 2027-01-06 13:33 UTC it is erased, and until then it can only be read.
To keep it, run yw-server admin project keep widgets.
```

No `yw` command and no route of the API begins a deletion: the token of an admin lies in files that agents read.

**Until then** the project can only be read. Every change is refused with `409 project_ends`, which names the time and
who asked, and every page says so at the top. Nothing goes to the tracker, no notification is sent, and nobody joins.
Its items can still be [downloaded as a file](api.md#every-item-as-a-file). A run at work stops at its next request; its
work stays on its machine, and `yw run log` says why (see [Recover a run](#recover-a-run)).

**To keep it**, an admin presses *Keep the project* at the top of any page or runs `yw admin project keep`, or the
operator runs `yw-server admin project keep widgets`. Everybody can change it again, and what waited for the tracker is
written. The time that passed is not given back: claims, slots and worktrees that went silent meanwhile are released
like any others. `yw run resume` takes up a run that stopped. A `yw run listen` that is still open says once that the
project is to be deleted, goes on asking, and listens again by itself once the project is kept.

**After 7 days** the project is gone for everybody at once: its tokens, browser sessions and invitations are unknown.
Its records are erased by the next daily pass, a part at a time, so that the other projects can go on writing. Until
that pass begins, `yw-server admin project keep` still brings the project back; afterwards it is refused. A pass that
the server's stop cut off is finished by the next one. The slug is free once everything is erased.

**What stays after that:**

- The snapshots taken before hold the project, with its conversations and the hashes of its members' tokens, until they
  are deleted. [How long records are kept](#how-long-records-are-kept) says when that is. Delete them, and the copies
  you took off the host, by hand when it has to be sooner.
- The database file keeps its size. What was erased leaves room in it for new records.

**At once.** `yw-server admin project delete widgets --now` erases without waiting, and cannot be undone. It takes only
a project that is to be deleted already, or one that [moved to another server](#after-the-move); a project in use is
refused.

## How long records are kept

A background task removes what is past its date once when the server starts and then once a day, each project in a
transaction of its own; it stops with the server, finishing a pass it is running, before the write-ahead log is
checkpointed.

| Record | Kept |
|---|---|
| A conversation and its messages | 180 days after its last message; while it is about a work item that is still open (not done, not dropped), as long as the item is; while it carries an escalation no arbiter has settled, until one does. The link from a claim to its conversation goes with its conversation |
| An event of an item's history, kept for good: `item_created`, `item_updated`, `item_changed`, `item_moved`, `hold_set`, `hold_lifted`, `note_added`, `note_changed`, `note_removed`, `file_attached`, `file_removed`, `linked`, `unlinked`, `item_dropped`, `stage_changed`, `evidence_given`, `qa_told`, `item_published`, `dependency_added`, `dependency_removed`, and of a claim `claimed`, `taken_over`, `released`, `released_stale`, `force_released`, `completed`, `completed_by_merge`, `completed_by_close`, `review_started`, `review_ended`, `item_reopened`, `areas_handed_on`, `claim_passed`, and of a pull request `pr_merged`, `pr_closed`, `pr_dropped`; and `label_changed`, as the history goes on naming a label the way it was called then | for good |
| Any other event of the log (a renewal, a grant, a slot, a message, a footprint, a worktree, a report, a reaction to a note, a managed run's state) | 90 days |
| A note and the reactions to it | until its author deletes it; the history keeps that there was one, not what it said. A snapshot taken before still holds it |
| A file of an item | until who attached it or an admin removes it; the history keeps what it was called. Its bytes stay longer, see [Files](#files) |
| A file of a note | as long as the note, unless it is removed first |
| A file sent ahead of a note that never came | 24 to 48 hours |
| Which items a member follows, what news they read, and which steps they took to their first run | until the member is removed |
| A text a member saved for themself | until they delete it or are removed. A snapshot taken before still holds it |
| Where a managed run last stood, how it ended and why, and the name its member gave it | for good |
| A member's note about a run of theirs, and the names they gave to its sessions | until they delete them or are removed. A snapshot taken before still holds it |
| The story of a managed run's change: why it was made and what it brings | for good when every member may read it (`describe = true`); otherwise until its member is removed |
| A picture that such a story shows | until the run tells a story without it; otherwise as long as what the run did step by step, below. The window then says that it is no longer kept |
| What a managed run took and was started with, the sessions of its agent, and how its open pull request differed from what it knew | until its member is removed |
| A picture a member sent to the agent of their run | once the agent has it, as long as what the run did, in the next row; before that, until the member takes the words back or replaces its picture; 24 to 48 hours when no words came for it |
| What a managed run did, step by step, and what it changed | 30 days after the run ended; 90 days after its last report when it never said that it ended; until its member is removed, when that comes first. In a project that moved to another server too |
| What a member asked of their machine in the browser | until it is carried out or its member puts it away; when it came to nothing, 7 days after it was refused or could no longer be taken or answered for. In a project that moved to another server too |
| A day's report of a member's machine | as long as the events of that day (90 days) |
| What an integration last said of a pull request | 90 days after it last reported the pull request |
| That a session works in a checkout | an hour after the session last reported it, as long as the report counts; until the session ends, when it ends first |
| A write to GitHub under a member's token | an hour, the window the token's 400 writes an hour are counted over |
| A commit status the forge wrote | while its commit is the head of an open pull request the forge has read; once a new commit is pushed or the pull request ends, nothing writes on that commit again |
| A browser session | 12 hours after it was last used |
| An invitation | 30 days after somebody joined with it, it was withdrawn or its 7 days ran out. The address it was mailed to goes as soon as it is used or withdrawn, and at the first pass after its 7 days. In a project that moved to another server too |
| A proposal of a candidate | 180 days after it closed; the last one published to each recipient and the last one that failed there stay, since they tell what works there. An open one is never removed |
| A project that is to be deleted | 7 days, and then until the next pass, which erases it (see [Delete a project](#delete-a-project)) |
| A snapshot | the newest `YW_SNAPSHOT_KEEP`, and of those none older than 30 days, but the newest always |
| A notification still waiting to be sent | withdrawn by the first pass a day or more after it was made, in every project served here, whether or not a channel is left to send it on |
| A notification and its sends | 30 days after it was sent, given up or withdrawn |
| A channel waiting for its code | until its code expires |

In a project that is to be deleted, a pass removes only what a managed run did, the pictures sent to its agent, what a
member asked of their machine, invitations with the addresses they were mailed to, and browser sessions past their end.
Everything else in this table stays until the project itself is erased.

An item's history is the store of record: it is never pruned, so the database grows with the work and its snapshots are
the only copy of it (see [Snapshots](#snapshots)). Each pass that removed anything appends one `pruned` event with the
counts (`threads`, `messages`, `events`, `tracker_writes`, `forge_statuses`, `proposals`) to the project's log. The
steps of runs are not counted, and a pass that removed only those appends no event. A `pruned` event logged before 0.3.0
has no `tracker_writes` or `forge_statuses`, and one logged before 0.10.0 no `proposals`: each reads as 0. A reader
whose cursor is behind the events removed — an integration that was off for longer than the log keeps — is answered `410
cursor_expired` (`details.pruned_through`, the newest event any pass deleted): it reads the state again, then follows
the log from the start (`after=0`). The steps of one managed run take up to about 32 MiB until they are deleted, and
each snapshot made meanwhile holds them until it is deleted itself: plan the disk for both. So does every file: see
[Files](#files).
An admin deletes a conversation at once with `yw admin thread delete <id>` (a secret pasted by
mistake): its messages go, and the log keeps a `thread_deleted` event with its id alone.

When a project's stored settings no longer parse (a rule kind this build does not know, after a rollback for example),
the retention reads no settings and runs for that project as for any other; an `ERROR` *the retention could not be
applied to a project* means it did not run for that project. Pool beats keep their holds alive and pull-request state
reports keep recording the state, but neither records a branch. Most other requests for that project fail with an
internal error meanwhile.

## Files

Members attach files to items and to notes, up to 10 MB each, and the database holds them. A backup and a move to
another server therefore take them along, and nothing else has to be copied.

- **Room.** The files of one project hold 1 GB together unless `YW_FILES_LIMIT` says otherwise. The limit is the same for
  every project of the server. A project that holds more than a lower limit keeps its files and takes no new ones until
  enough are removed. `0` takes no new files anywhere; those there stay readable. The pictures that runs show, and those
  that members send to the agents of their runs, are held in the same room and count toward the limit (see [Show what a
  change looks like](#show-what-a-change-looks-like)).
- **Disk.** Every snapshot holds every file. Plan for `YW_SNAPSHOT_KEEP` times the whole database: with the 28 snapshots
  kept by default, 1 GB of files takes up to 28 GB in the snapshot directory. Keep fewer snapshots or lower the limit when
  that is too much.
- **A file removed by mistake** is in the snapshots taken before.
- **A secret attached by mistake.** Remove the file: nobody can open it any more. Its bytes stay in free pages of the
  database file until new data takes their place, and in every snapshot taken before until that is deleted. Treat the
  secret as leaked and replace it.
- **A proxy of your own** in front of the server has to let a body of 10 MB through and wait 2 minutes for it. The Caddy
  files of `deploy/` set neither limit. When a proxy cuts a file off, the page says that no answer came.
- **What a browser does with a file.** It shows a picture and saves everything else. A file runs no script, whatever it
  is called. yw does not scan files for malware, and hands a photo over with whatever data the camera wrote into it.

## Code graphs

Members publish the [code graphs](code-graph.md) of the project's repositories, and the server keeps them in a file of
their own beside the database: `/data/yw.db.code` in the image. It is created when the server starts. `YW_CODE_DATABASE`
names another file, and `off` keeps no graphs at all.

- **It is no store of record.** Everything in it is made from the code, and the next publications fill an empty file
  again. No snapshot holds it, a move to another server leaves it behind, and it needs no backup.
- **Room.** The settings of a repository say how many generations of each branch are kept (`keep`, 5 by default). The
  newest generation of a commit also stays while a kept branch, or one that is being published, is compared with it. A
  generation shares with the others what did not change. Once an hour the server deletes what no generation needs any
  more: older generations, publications that ended, branches other than the default one that nobody published to for 30
  days and no live claim records, and the graphs of projects and repositories that are gone. The file does not shrink;
  new data takes the room.
- **One server.** The server holds `<file>.lock` as it holds that of the database (see [The lock file](#the-lock-file)).
  A second server with the same file serves everything but the graphs.
- **When the file cannot be used**, the server starts and serves everything else, and the routes under `/v1/code` answer
  `503 code_graph_unavailable`. The log says why, in a line with *the file named by YW_CODE_DATABASE cannot be used*. For
  a damaged file, or one that a newer release wrote: stop the server, move the file away with its `-wal` and `-shm`
  files, and start the server. For a file that another process holds, give this server one of its own.
- **A proxy of your own** in front of the server has to let a body of 2 MiB through and wait 30 seconds for it. It also
  has to take a long address: a question about code stands in the address of its request, and 2000 characters can make
  24 KB of it. The server writes no question to its log. Many proxies write whole addresses to theirs.

## Snapshots

With `YW_SNAPSHOT_DIR` set, a background task writes a consistent copy of the database (`VACUUM INTO`) every
`YW_SNAPSHOT_EVERY`, starting as the server starts, and keeps the newest `YW_SNAPSHOT_KEEP`, of which it deletes
those older than 30 days too. The newest snapshot is never deleted, however old it is.

- A snapshot is named `yw-<UTC timestamp>.db`, such as `yw-20261019T215526.072Z.db`, so the names sort by age. It
  is written under a hidden temporary name, flushed to disk and renamed, so a file with a final name is whole. A crash
  in the middle can leave a hidden `.yw-<UTC timestamp>.db.partial` file; the next snapshot removes such a file once
  it is more than an hour old.
- Only files of that name form are counted or deleted; the directory may hold other files. Snapshots named
  `dibs-<UTC timestamp>.db` (and their `.dibs-…partial` files), written before 0.2.0, belong to the same series: they
  are ordered by their timestamp with the `yw-` ones, count toward `YW_SNAPSHOT_KEEP` and the 30 days, and are deleted
  like them.
- `yw-server admin snapshot` writes one now (and applies the retention). The server logs each snapshot's size and
  duration.
- Snapshots on the same disk as the database protect against a mistake, not against losing the machine. Copy the
  directory off the host on a schedule. Do not copy the live `yw.db`: it is in write-ahead-log mode, and a file copied
  while the server runs may miss what is still in the `-wal` file.

### Copying snapshots off the host

The database is the store of record for the work items: their history is kept for good (see
[How long records are kept](#how-long-records-are-kept)), and nothing else holds it, so a host lost without an off-host
copy loses it. Any copy of the newest file of `YW_SNAPSHOT_DIR` is a backup. This job, run on the host as a user who
may read the snapshot directory (in the compose example, `snapshots/` in the directory of `compose.yml`, written
`<compose_dir>/snapshots` below), copies the newest snapshot to another machine over SSH; `<compose_dir>`,
`backup.example.com`, the user and the target directory are yours to set:

```sh
newest="$(ls -1 <compose_dir>/snapshots/yw-*.db | sort | tail -n 1)"
rsync --archive "$newest" backup@backup.example.com:/backups/yw/
```

A snapshot is named `yw-<UTC timestamp>.db`, so the newest sorts last. Run the job from cron or a systemd timer a little more
often than `YW_SNAPSHOT_EVERY` (every 6 hours unless set), and keep the copies a restore needs (see
[Restoring](#restoring)). Keep them away from the key file: the snapshot holds the GitHub tokens only as ciphertext
(see [The key file](#the-key-file)).

## Matching by meaning

The server keeps an index of every item's words and of its meaning, so that an item can be found by a phrase that
shares none of its words. The meaning comes from an embedding model the server runs on its own CPU,
`bge-small-en-v1.5`, published under the MIT licence. The server sends no text anywhere and fetches nothing.

The model is three files in one directory, which `YW_EMBED_MODEL_DIR` names: `config.json`, `tokenizer.json` and
`model.safetensors`, about 130 MB in all. The image carries them. To give them to a server you run without the image,
download them from the model's Hugging Face repository at revision `5c38ec7c405ec4b44b94cc5a9bb96e735b38267a`:

```sh
mkdir -p /srv/yw/models/bge-small-en-v1.5 && cd /srv/yw/models/bge-small-en-v1.5
for file in config.json tokenizer.json model.safetensors; do
  curl -fsSL -o "$file" "https://huggingface.co/BAAI/bge-small-en-v1.5/resolve/5c38ec7c405ec4b44b94cc5a9bb96e735b38267a/$file"
done
sha256sum -c /path/to/yw/deploy/embed-model.sha256
```

- The server checks each file's SHA-256 when it starts, against the digests in `deploy/embed-model.sha256`. A file
  that is missing, cannot be read or holds other bytes leaves matching by meaning off: the server still starts, matches
  items by their words alone, and logs a warning, *matching by meaning is off; the model directory cannot be used*,
  that names every file at fault. Fetch those files again.
- Without `YW_EMBED_MODEL_DIR` the server logs that matching by meaning is off, and indexes items by their words.
- With the model, the server logs *matching by meaning is on* with the model's name and version, and how many threads
  it takes. The model's work runs on threads of its own, `YW_EMBED_THREADS` of them (half the host's cores by
  default), so indexing many items at once leaves the other cores to the services beside it.
- Each item's vector records the model's version, which changes with the files' digests. After an upgrade that
  changes the model, the server embeds every item again in the background; until then, items are found by their words.
- An item matches by meaning when the cosine between its vector and the phrase's is at least 0.55. `yw new` and a claim
  use the same bar to find similar items, so a phrase that shares no word with an item (`night theme` against `Dark
  mode`) still brings it up. The bar is part of the server and is not set.

The same model serves questions about published code that name no definition (see
[Ask without a checkout](code-graph.md#ask-without-a-checkout)). For them the server describes the definitions of each
repository in the background, and keeps their vectors in the file of the [code graphs](#code-graphs):

- **What is described**: the newest commit that was published of the default branch, and at most 50 000 definitions of a
  repository, functions, methods and types first. Other branches and older commits are found by words only.
- **What the model reads**: what a definition is, the words of its name and of what holds it, and the name of its
  package. It reads no code, no comment and no path, and nothing of this leaves the server.
- **Items go first.** The model gets at most 32 definitions at a time, and an item that is written meanwhile waits for
  one such batch at most. Until all definitions of a commit are described, an answer says that meaning was not ready.
- **Room**: the vector of a definition has 384 numbers of 4 bytes, so 50 000 of them take about 75 MB in the file of the
  graphs. This is calculated, not measured. A definition that did not change shares its vector with the commit before,
  and the hourly deletion lets go of the vectors that no kept commit needs.
- **Another model** describes every definition again, as it embeds every item again.
- **A question waits** one second for the model at most, and is then answered by words only. When the model fails for
  the definitions, the log says so and the server tries again.

## Slots

A project declares its slots — the shared actions one member does at a time — in its settings, beside its areas, and
applies them with `yw admin settings apply <file>`; `docs/api.md` lists every field. A slot's command patterns live
only there, never in a checkout's `.yw.toml`:

```toml
[[slots]]
name = "deploy:staging"
max_hold = "30m"
group = "staging"
commands = [{ matches = '^deploy\.sh staging( |$)' }, { matches = '^make deploy', unless = '--dry-run' }]

[[slots]]
name = "db:staging"
max_hold = "1h"
group = "staging"
run_only = true
freezes = ["refs/heads/main"]
commands = [{ matches = '^migrate( |$)' }]
note = "a migration runs inside yw slot run"
```

- **Prove the patterns before applying them.** `yw slot test settings.toml -- '<command line>'` prints the simple
  commands a line splits into and the slot it needs, without a server; run it over a table of the real command lines.
- **`max_hold`** ends a hold its member forgot. While somebody waits, a holder can renew only up to twice `max_hold`
  from the take.
- **`group`** makes slots exclude each other: a deploy and a migration of the same environment in one group are never
  held at once.
- **`run_only`** slots are done through `yw slot run <slot> --purpose … -- <command>`, which keeps the hold alive with
  a heartbeat every 30 seconds and releases it with the command's exit status. To stop a run from a script, send
  `SIGTERM` to `yw slot run`: it passes the signal to the command and records it as the release's exit. A run whose heartbeats stop for 2
  minutes is shown stalled, not freed; another member takes it over only with `yw slot takeover <slot> --reason …`.
- **`freezes`** names branches nobody but the holder may push while the slot is held; a tag is refused there.
- Removing a slot from the settings ends its hold, its queue and its offer in the same change.

The server sweeps the slots every 30 seconds — expiries, stalls, lapsed offers, silent waiters, and the offer to the
next waiter — for every project served here with a hold, a waiter or an offer (the same sweep then applies the
[waiting areas](#feature-work-over-debt-work)). The sweep stops when the server is told to stop,
after the requests in flight, and finishes a sweep it is running before the write-ahead log is checkpointed. An admin
ends any hold with `yw admin slot force-release <slot> --reason …`; the holder is sent the reason.

## Local runs

The client owns the branch, agent processes and private journal. Start with the [run settings](../README.md#runs-a-work-item-taken-to-a-pull-request)
in the common Git directory, whose keys are all told in [the keys of `run.toml`](run-settings.md). Keep that file and
the programs it invokes under the operator's control.
Checks execute repository code as the local user. Give them only the permissions and environment they need.
Run `yw doctor` and `yw run preflight` before your first item. An offline check cannot establish a live
sign-in, prove that hooks fired, reserve a worktree or confirm remote write permissions.

Upgrade the server before using the new run client. The client needs support for run notes,
conditional release and pull request settlement even when labels are off. An older server may
reject a handoff after the agent has worked. Keep the journal and resume after upgrading.

An answer that is a note on the item is kept, whatever fails after it. When the server cannot be reached then, or the
process is cut off, use `yw run resume <run>`: the run goes on with that answer. When nobody holds the item any more,
the run claims it again first. While the server refuses the claim, because another member holds an area of the run for
example, the run goes on waiting: resume it once nothing is in its way. If the process was cut off before it heard that
the note was made, the run says that it still waits. Type the same answer again then: no second note is made. A
different answer to the same question is refused.

For browser replies, upgrade the server and the local runner together. Run
`yw run --wait-for-answers <item>` on the machine that owns the checkout. The signed-in
owner can then reply on [Questions](../README.md#answer-in-the-browser-or-telegram). A saved reply
can wait while the machine is offline. If the process has exited, start
`yw run watch <run>` on that machine. Check `yw run log <run>` for the next stage.
The web server records a reply and leaves the hold in place until the local handoff.
Closing the browser does not cancel a run.

`yw run listen` in the checkout does the same for every run of the project on that machine, and carries out what its
member asks for on the Kanban screen (see [Runs asked for in the browser](#runs-asked-for-in-the-browser)).

Browser alerts require permission on a secure origin and an open tab with live updates.
They are independent of the delivery channels in `yw notify`. If a member reports a
missing alert, check the Questions page, browser permission and the tab's alert setting.

After a delivering merge, `yw run status` waits for the project tracker to record it before finishing the run's
settlement. For a project without a tracker, an authorized importer or admin reports the verified merge via
`POST /v1/prs/merged` with the forge's merge timestamp. Run `yw run status` again to record the checked evidence
and finish settlement.

### Have the run settings made for you

`yw init` looks at the project in the folder that you are in, shows which of its own commands would judge the work of a
run, and writes those that you agree to into `run.toml`. It needs no server and no sign-in, and works on macOS and
Linux. While it looks, it changes nothing and starts no program but `git` and the extensions that you name.

1. In the checkout, look first:

   ```sh
   yw init --look
   ```

   For a project in Rust with a web part, it prints this and more:

   ```text
   It consists of:
     the top: cargo, Cargo.toml
     docs: documents, 1 file
     web: npm, web/package.json

   To make a tree ready for work:
     [x] cd web && npm ci
           usual for npm: web/package-lock.json
           id: prepare:web:npm

   To judge the work:
     [x] cargo test
           usual for cargo: Cargo.toml
           id: check:.:cargo:test
     [x] cd web && npm run test
           web/package.json:5
           runs: node --test
           id: check:web:npm:test
   ```

   Below each command you see where the project says so, what the script behind it does, and whether its program is
   missing on this machine.

2. Write it:

   ```sh
   yw init
   ```

   It shows the rows that it adds, asks, and ends with *Written to … run.toml*. In a script, `--yes` agrees. New
   settings also get the branch that work begins from, `base`, when your clone says which branch of its remote is the
   first one. The remote is `origin`, or the only one there is. When the clone does not say it, runs begin from
   `origin/main`, if there is such a branch. For another branch, and for a remote with another name, write
   `base = "<remote>/<branch>"` under `[run]`. In a repository without a remote, write `base = "<branch>"`: a run that
   only answers can begin then.

3. See whether the checks work in your folder:

   ```sh
   yw init --run-checks
   ```

   It asks, runs the checks one after another as a run would, and says of each whether it passed. A failed one shows its
   last lines and names the file with the rest. The status is 1 when one of them did not pass. All of them together
   have the time that one run has for all of its work: `time` under `[run]`, an hour without it. A check for
   which none is left is not run. The commands that make a tree ready are not run either, so install what the checks
   need first. Checks that an extension makes are left out, and so are those with `on`: only a run asks for their place.

4. `yw run preflight` says whether a run can start here now.

**What is taken.** `yw init` takes the commands marked `[x]`. Beside the commands of a workflow in `.github/workflows`
it knows the scripts and the usual checks of Cargo, Composer and npm, with pnpm, Yarn and Bun. A command marked `[ ]`
may need more than the code, such as a browser, or is one that yw is not sure of. A script that changes the work or
never ends, as far as its words tell, is marked so too: `eslint . --fix`, `php-cs-fixer fix` or `jest --watch`. `[?]`
stands where the project does not decide, because it has the lock files of two package managers for example. You decide
with these options, each of which you can give several times:

| Option | What it does |
|---|---|
| `--take <id>` | Takes this command too. |
| `--leave <id>` | Leaves it out. yw proposes it again only when the project says something else. |
| `--set <id>='<command>'` | Takes your command in its place. |
| `--check <name>='<command>'` | Adds a check of your own. |
| `--extension <manifest>` | Has an [extension](extensions.md#say-what-a-project-consists-of) look at the project too, for what yw does not know. What it proposes bears its name, and you take each command with `--take`. |

yw recognises projects in Python, Go, Gradle, Maven, Ruby, .NET, Swift, Elixir, Dart, Deno and CMake by the names of
their files, and does not know how they are judged. Name their checks with `--check`, or ask an extension. A run needs
one check at least: without any, no run settings are written.

**When the project changes,** run `yw init` again. It compares the project with your settings and with your earlier
answers, which it keeps in `init.toml` beside `run.toml`, and proposes the difference alone. It never removes a row, and
changes one that you wrote or changed yourself only when you name it with `--take` or `--set`. A row that the project
names no more is told, and stays until you delete it. `--look --all` also names what is in the settings already and what
you left out. In settings that are there, a new command is not marked: take it with `--take`.

**The file for everybody.** `yw init --server <url> --project <project>` also writes `.yw.toml` at the top of the
checkout, which leads everybody who works in the repository to its project. Commit it: yw commits nothing.
`--repo <name>` says which of the project's repositories this one is, where it has several.

| Message | What to do |
|---|---|
| *There are no run settings to write: a run needs a check that judges the work, and none is chosen.* | Take a proposed one with `--take` or `--set`, or name your own: `--check tests='make test'`. |
| *Nothing was written, for runs that are not over began with other commands: …* | Let these runs end first. With `--despite-runs` the change is made all the same, and such a run publishes nothing until the settings are again what it began with. |
| *… was not changed: … These rows can be added there by hand: …* | `run.toml` is written in a way that yw does not change. Copy the rows into it. |
| *Nothing was written: run.toml or init.toml in … is a link, and yw writes through none.* | Put the file itself there. |
| *Runs work beside the main work tree of a repository, and this one has none: …* | You are in a work tree of a bare repository, for example. Clone the repository without `--bare`, and run `yw init` there. |
| *… .yw.toml is there and holds nothing that yw can read, …* | Something that is no file has this name, such as a link that leads nowhere. Remove it, and give the command again. |
| *What you answered to yw init before is not known: …* | `init.toml` cannot be read. Put it right. Without the file, yw goes by the run settings alone. |

### Runs asked for in the browser

A member runs `yw run listen` on their own machine, in the checkout the runs are to start from
(see [Start, stop and resume runs from the browser](../README.md#start-stop-and-resume-runs-from-the-browser)). It asks
the server every 2 seconds what to do, and begins a separate `yw run` process for each thing. The server never connects
to the machine.

- **When it counts as listening.** From its first answer until it ends, or until the server has heard nothing of it for
  45 seconds.
- **When it ends.** With Ctrl-C, on a signal of the system, or when you press *Stop listening…* at the machine in the
  web *Settings*. It finishes the request it is carrying out, tells the server that it listens no more, and exits with
  status 0. Runs at work go on. What waits for it can still be taken for 12 hours after it was asked for, once it
  listens again, and the page offers to withdraw it. Only the machine starts it again: in a terminal, or with [a
  service](#keep-a-machine-listening-with-a-service).
- **Which yw it is.** The settings show the version of yw that listens, as its requests name it. When
  [`YW_LATEST_CLIENT`](#client-versions) is newer, they show that too, with `yw self-update`.
- **One request, one process.** A request begins one process at most, also when the listener or the machine goes down in
  between. The next listener says how a request went that the last one left. When it cannot tell, it refuses the request
  and begins nothing: ask again.
- **What it keeps.** `run-orders/` in the state directory, readable by the member alone, holds a directory for each
  request under way. What the process of the request prints is in the file `output` there. The directory is cleared once
  the server knows how the request went. For a start or a resume that is when the work begins, so what the process
  prints after that is not kept. When a process ends without a reason, the refusal names the file with what it printed,
  and that file stays for 7 days. No line of it goes to the server.
- **What a refusal says.** The server gets one sentence. Where the reason repeats what Git or `gh` printed or what
  `run.toml` holds, the sentence leaves that out, and the terminal in which `yw run listen` runs prints the whole reason.
- **What it tells of your settings.** The names of the profiles in `run.toml` and, for each and for `[run]` itself, the
  programs of both roles with their model and reasoning effort, or why no run can work with them, which can name a [tool
  server](#give-an-agent-variables-and-tool-servers). Where nobody would review the work, it says that, and why when a
  reviewer is missing. A program that has to be kept apart from your own setup is started to prove that it is, once a
  minute, and every 15 seconds while it is not. That takes 8 seconds at most, and a listener told to stop meanwhile ends
  after it. With `bring_in_base` Git is asked for its version as often. When the file cannot be used, the server hears
  only that, and the listener prints why. Of the [pipelines](#give-runs-an-order-of-their-own) it tells the name and the
  title, without characters that no reader sees, and whether its runs end with an answer. One that cannot be followed is
  told by its name alone, without what its file holds. Unless you open a form of the next two points, the listener
  itself sends nothing else of `run.toml`. The reports of a run carry its limits: the time, the cost, the tokens and the
  fix rounds it may take. Only you can read all this there. The listener reads the file again every few seconds, so a
  change needs no restart.
- **What it tells and changes when you ask.** *Change…* at a machine in the web *Settings* asks the listener for the part
  of `run.toml` that can be changed there, and saving asks it to write that part
  (see [Change how runs work from the browser](#change-how-runs-work-from-the-browser)). The answer holds, for `[run]`
  and every profile, the program, the model and the reasoning effort of both roles, whether a time limit is set, and
  whether the agent has variables and tool servers of its own. It holds the pipeline, the base, `branch_prefix`,
  `describe`, `[run.pull_request]` and the text of `pull_request.md`. It also names the programs yw can run there, each
  with the [models known for it](#change-how-runs-work-from-the-browser), and the runs whose open pull request has a
  description. A program the file names and yw does not know is told only as unknown, and a base that is no branch only
  as set in the file. The names and values of variables, the tool servers, the checks, the commands, the views and the
  limits are not in the answer.
- **What it tells and changes with its code.** Started with `--commands-from-browser`, the listener also shows and
  changes the commands that runs execute, the variables and tool servers of agents, and the pool of worktrees, for
  whoever types the code of its terminal into the web *Settings* (see [Change the commands of runs from the
  browser](#change-the-commands-of-runs-from-the-browser), [Change what agents are given from the
  browser](#change-what-agents-are-given-from-the-browser) and [Change the worktree pool from the
  browser](#change-the-worktree-pool-from-the-browser)). So it does with the files that describe its pipelines (see
  [Change pipelines from the browser](#change-pipelines-from-the-browser)). With *Look at the project…* it [reads the
  files of the project that say how it is judged](#take-the-commands-of-the-project-in-the-browser), and tells the
  commands in them, the beginning of the scripts behind these, and the names of the files. With *Check this machine…* it
  looks at what `yw doctor` and `yw run preflight` look at, for 20 seconds at most, changes nothing, and tells what it
  found: whether yw and `gh` are signed in, which programs are missing, and why an agent of your settings cannot work,
  with the names and the paths that such a reason holds. Both the ask and the answer pass through the server sealed with
  that code, and it cannot open them.
- **What it reads out while you look.** While a page of yours shows the output of a run or where its files are, the
  server passes on what you ask of the run's machine: the list of what its programs printed, up to 256 KiB of one of
  them at a time, the paths of the run's worktrees, and that a worktree be opened for you or removed. The listener
  answers with its next request. The server holds an ask and its answer in memory for a minute and a half at most and
  writes neither to the database. An ask that no listener answered within a minute is gone, and a restart of the server
  forgets them all. The same holds for what you ask of `run.toml`.
- **What a run can begin from.** While the form that starts a run is open, the page asks the machine for it. The machine
  reads the open pull requests from GitHub with its `gh`, and sends of each the number, the title, the author, the
  branches and the commit. It also sends the names of the branches a run can go into, 1,000 at most, and the 50 runs
  started last whose work another can begin from. It takes up to 30 seconds. When GitHub does not answer, the page says
  so and still offers the branches and the runs. While `gh` is missing or signed out there, it leaves out the runs that
  have a pull request: a run that begins from one of them has to read that from GitHub.
- **Which files conflict, and deleting the work of a run.** The machine does what
  [`yw run conflicts`](#see-which-files-conflict) and [`yw run delete`](#delete-the-work-of-a-run) do, and sends the
  names of the files, or of the commits that would be lost. A deletion is a process of its own, which goes on when you
  close the page.
- **The names of files, when you type `@`.** In a field that [offers files](../README.md#web-ui) the page asks a machine of
  yours for the names of the files Git tracks there and of the new ones it does not ignore. The machine sends their
  paths in the repository, never what a file holds: 5,000 names and 256 KiB at most. It takes up to 5 seconds for the
  list, and requests to start or stop a run wait meanwhile. For a run it lists the worktree the run works in, or the
  checkout the run began from when there is none. Only you see the names. They pass the server as any other ask does,
  and the listener neither prints them nor writes them down.
- **Candidates.** For the page *Candidates* the machine tells which [candidates](releases.md) it keeps and what came of
  their checks, with the end of what up to 5 failed ones printed, 16 KiB of each at most. Of `release.toml` it tells
  names, limits and which variables are missing, but no command and no value. Only you see this, and it passes the
  server as any other ask does. What you have it do there is a `yw candidate` command in a process of its own, which
  goes on when the listener ends. It has the variables and the `PATH` of the listener. What such a process printed is in
  `candidates/<repository>/asked/` in the state directory. It is removed after 7 days, when the next one begins. An ask
  that the machine came to more than a minute late begins nothing.
- **Worktrees opened for you** are at `<checkout>-runs/<run>-open` (see
  [Follow, stop and pick up runs](../README.md#follow-stop-and-pick-up-runs)). When it starts and then every 10 minutes,
  the listener looks for those whose run is over, or whose pull request waits, reads that pull request as `yw run
  status` does, and removes the worktree once the run is settled, after the commands of
  [`[[run.clean_up]]`](#a-tree-that-was-opened-for-you). One that holds changes stays, and `yw run tree <run> --close`
  says so. While it is looked at for the last time it is at `<checkout>-runs/<run>-open-closing`. When the
  process ends then, as with a restart of the machine, the next `yw run tree <run>`, with `--close` or without, moves it
  back first. Files that the system does not let it delete are left at `<checkout>-runs/<run>-open-closed-1`. The
  listener names that directory once, when it removed the worktree or at the next such look, and once more after it was
  started again; when the run is over it tries again every 10 minutes.
- **What the programs of a run printed** stays on the machine, in the state directory of yw. Once a day the listener
  deletes it for every run that is over and whose last program ended more than 30 days ago; `yw run status` does the
  same for the runs it shows. The list of the programs stays, with how much each printed.
- **What the machine lacks.** It asks `gh auth token` once a minute whether `gh` is signed in to github.com, and every 5
  seconds while it is not. It throws the token away and tells the server only that `gh` is missing or signed out. The
  board then starts only runs there that [end with an answer](#end-a-run-with-an-answer), by a pipeline that you choose,
  and none where the machine has no such pipeline. `gh auth login` on the machine puts it right.
- **After a restart of the machine** start `yw run listen` again. It goes on with no run by itself: a run that nothing
  works on says so on its card, and *Have it go on…* resumes it.
- **An update of yw** (`yw self-update`) takes effect for the next process it begins. The listener itself stays on the
  old version until you start it again. A run at work stays on it until its process ends: when the run asks you
  something without `--wait-for-answers`, when it is held up, when its pull request waits for you, or when it is over.
  Let the run come to that by itself. A run that you stop before it has a pull request ends for good. When you say
  something with a picture to a run whose yw takes no pictures, the words wait and the page says why. After the update,
  the next `yw run answer <run>` or `yw run resume <run>` hears them. For a new session, another agent, a review or a
  return to an earlier turn, see [When what you ask of a run has to wait](#when-what-you-ask-of-a-run-has-to-wait).

#### Keep a machine listening with a service

`yw run listen` needs no terminal, so a service of your own account can start it when you sign in to the computer, and
again when it fails. In a service it takes no `--commands-from-browser`, because its code is shown in a terminal alone.

Before you make the service, run `yw run preflight` in the checkout. Sign in with `yw login`, without `--keychain`: a
service can start before the credential store is open. The service has an environment of its own. Its `PATH` has to name
the directories of `yw`, `git`, `gh` and the programs of your agents, and a variable that `run.toml` passes on has to be
set in the service too.

On Linux with systemd, write `~/.config/systemd/user/yw-listen.service`, with the paths of your computer:

```ini
[Unit]
Description=yw takes runs from the browser

[Service]
WorkingDirectory=%h/src/widgets
Environment=PATH=%h/.local/bin:/usr/local/bin:/usr/bin:/bin
ExecStart=%h/.local/bin/yw run listen
KillMode=process
Restart=on-failure
RestartSec=10
RestartPreventExitStatus=1 2

[Install]
WantedBy=default.target
```

`KillMode=process` is needed: without it systemd ends the runs at work together with the listener. `Restart=on-failure`
starts the listener again when it failed, and leaves it alone after *Stop listening…*, which ends it with status 0.
With status 1 the checkout listens already, and with status 2 no run could start there or your token was revoked:
starting the listener again mends neither. Then:

```sh
systemctl --user daemon-reload
systemctl --user enable --now yw-listen
journalctl --user --unit yw-listen --follow
```

The last command shows what a terminal would show. To have the service run while you are not signed in to the computer,
run `loginctl enable-linger`.

On macOS, write `~/Library/LaunchAgents/com.example.yw-listen.plist`. A path in it is written out, without `~`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.example.yw-listen</string>
  <key>WorkingDirectory</key>
  <string>/Users/alice/src/widgets</string>
  <key>ProgramArguments</key>
  <array>
    <string>/Users/alice/.local/bin/yw</string>
    <string>run</string>
    <string>listen</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>/Users/alice/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin</string>
  </dict>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>StandardOutPath</key>
  <string>/Users/alice/Library/Logs/yw-listen.log</string>
  <key>StandardErrorPath</key>
  <string>/Users/alice/Library/Logs/yw-listen.log</string>
</dict>
</plist>
```

`SuccessfulExit` with `false` starts the listener again after any failure, and leaves it alone after *Stop listening…*.
launchd cannot tell one failure from another, so it also starts a listener again whose token was revoked, every 10
seconds. After a token change, take the service away with the second command below, run `yw login`, and start it again.
Without `ProcessType`, macOS slows the runs down as work in the background. To start the service, and to take it away:

```sh
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.example.yw-listen.plist
launchctl bootout gui/$(id -u)/com.example.yw-listen
```

After *Stop listening…*, `systemctl --user start yw-listen` or `launchctl kickstart gui/$(id -u)/com.example.yw-listen`
has the machine listen again, and so does the next time you sign in to the computer. After `yw self-update`, restart
the service: a listener stays on the version it was started with.

#### Change how runs work from the browser

While `yw run listen` runs in a checkout, its member changes these settings of its `.git/yw/run.toml` in the web
*Settings*, under *My machines*, with *Change…*:

| In the form | In `run.toml` |
|---|---|
| *Agents*, *Work* and *Review* | `implementer`, `reviewer`, and `model` and `reasoning_effort` of their profiles |
| *Profiles* | `[run.profiles.<name>]`: add, copy, rename, change and delete |
| *Steps of a run* | `pipeline` |
| *Tell why the change is made and what it brings* | `describe` |
| *Template of that text*, *My template* | `template` of `[run.pull_request]`, and the file `.git/yw/pull_request.md` |
| *Open it as a draft* | `draft` of `[run.pull_request]` |
| *Work begins from* | `base`: another branch of the same remote, or of the checkout where it names no remote |
| *Branches of runs begin with* | `branch_prefix` |

Four more forms ask for a code: one for [the commands around the work, the variables passed on and the copied
files](#change-the-commands-of-runs-from-the-browser), one for [what the project
proposes](#take-the-commands-of-the-project-in-the-browser), one for [the variables and tool servers of
agents](#change-what-agents-are-given-from-the-browser) and one for [the worktree
pool](#change-the-worktree-pool-from-the-browser). Everything else is changed in the file alone: the views, `[run.ci]`,
`[run.labels]`, the limits, the timeouts, the remote of the base, and which label leads to which pipeline.

- **What is written.** yw changes the keys you changed. The rest of the file stays as you wrote it, with its comments
  and its order. The listener prints a line that names what was changed, without the values.
- **Time limits.** An agent of a profile that you rename or copy keeps the `timeout` the file sets for it. One that a
  profile begins to name in the form gets the `timeout` that `[run]` sets for the same role. The form says so at the
  agent. When a profile stops naming an agent, the `timeout` it sets for that agent is removed with it.
- **Variables and tool servers.** `environment` and `tool_servers` go the way of the `timeout`: an agent of a profile
  that you rename or copy keeps them, one that a profile begins to name gets those that `[run]` gives the same role, as
  far as its program takes them, and they go when the profile stops naming the agent. The form says that they are there,
  and never what they are.
- **A program that takes no variables or no tool servers** is refused for an agent that has some. Take them out first,
  in `run.toml` or in *Agent tools…*, or name another program.
- **The names that *Model* offers** are a help, not a limit. They are the models that the machine knows for the agent's
  program, 20 at most: first those that `run.toml` gives to agents in that program, then those that the program reported
  in runs of this repository, the latest first. yw looks for the reported ones in the project's 50 runs written last
  on the machine, and those in other repositories of the project count towards the 50. A program that does not report
  its model adds none. Neither does a run whose record does not name the program that each of its agents worked in, as
  one that an older yw wrote. You can type any other name of up to 200 letters, digits and `-._/:` that begins with a
  letter or a digit. yw does not check that the program has such a model.
  - An agent of a profile that names no program is offered the models of the program that `[run]` names for its role.
  - When `[run]` names none for that role either, only the names are offered that all the programs share which yw can
    choose by itself. The same holds for an agent of `[run]` that names no program, and for any agent whose program yw
    does not know. Name the program to see its own.
  - Where there is nothing to offer, *Model* is a plain field.
- **Another program for `[run]`.** A profile that names a model and no program would ask the new program for that model.
  The form refuses the change at the model of the profile: name its program or another model there first.
- **For which runs.** Those that begin next, also the ones you start in a terminal. A run at work and an interrupted one
  keep what they began with. `describe` is the exception, as told below.
- **When somebody else changed the file meanwhile**, nothing is written. The form keeps what you typed and shows beside it
  what the file says now. Look it over and save again. When all that still differs can be changed only in the file, such
  as a time limit or the remote of the base, the form says so: change it there if you have to, and press *Cancel*.
- **When no answer comes**, the page asks the machine whether the change was made. As long as it cannot, nothing can be
  typed into the form: see that the machine listens, then press *Look again*. The machine knows the last 16 changes it
  made by `run.toml.changes`, beside `run.toml`: a random name for each, and nothing of what was changed.
- **When a run is in the way**, nothing is written, and the form names the runs:
  - `describe` cannot be turned off while a run that began with it has no pull request yet, or while yw still works on
    the one it has, for example waits for its checks. Wait until each has opened its pull request and works no more, or
    stop them.
  - Nothing can be changed while yw 0.8.0 or older leads a run of the repository, since such a run ends at most of these
    changes. Wait until those runs are over, or stop them.
  - An agent or a profile cannot be taken away while an agent of an unfinished run holds a
    [variable](#a-run-that-already-began) that would go with it. The form says so at the agent or the profile, and names
    the runs. Let them end, or take the variable out first, in `run.toml` or with *Save anyway* in *Agent tools…*. An
    interrupted run then does not go on until the variable is back.

  A run that only waits for you with its open pull request does not keep `describe` on. The form names it, since that run
  cannot be resumed until `describe` is on again.
- **When the machine cannot write.** A `run.toml`, `pull_request.md` or `run.toml.changes` that is a link is left as it
  is. A change of `run.toml` is also refused when some of its lines end as on Windows and others do not: give all its
  lines the same end. For this and any other reason except a link, the terminal of `yw run listen` says why.
- **When the form does not open.** *Too old to change this from here* means that an older yw listens: run
  `yw self-update` on the machine and start `yw run listen` again. When the checkout has no `run.toml`, have it made
  first: with [*Look at the project…*](#take-the-commands-of-the-project-in-the-browser), which asks for a code, or with
  `yw init` on the machine. One that cannot be used is put right on the machine: `yw run preflight` says what is wrong.
- **An older yw on the same machine.** yw 0.8.0 and older refuses a `run.toml` with `branch_prefix` or
  `template = "own"`, and starts no run with it. Update every yw that works in the checkout first.

#### Change the commands of runs from the browser

The commands that runs execute on a machine are shown and changed in the browser only for somebody who has two things:
your sign-in, and a code that stands in the terminal of that machine. In the checkout, in a terminal, as yourself:

```sh
yw run listen --commands-from-browser
```

```text
Listening on alice-mac for widgets, as alice. Start, stop and resume runs from the board; press Ctrl-C to stop listening.
The commands that runs execute on this machine, what their agents are given and the pool of worktrees they work in can be read and changed in the browser, and the project here can be looked at for commands to take, with this code: 7KQ2-M9XD-RT4H-B3WP
Type it in the web Settings, under My machines, where you change how runs work here. It is good until this listening ends. Whoever has it and your token changes what runs execute here, sees what the project says of its commands, and reads what the agents are given, passwords too. Give it to nobody.
```

In the web *Settings*, under *My machines*, press *Commands…* at the machine, type the code and press *Open*. Small
letters do as well, and the dashes can be left out. The form changes these parts of the checkout's `.git/yw/run.toml`:

| In the form | In `run.toml` | Bounds of the form |
|---|---|---|
| *Before the work* | `[[run.prepare]]` | 20 commands |
| *Checks* | `[[run.checks]]` | 1 to 20 commands |
| *Before the push* | `[[run.before_push]]` | 20 commands |
| *After the work* | `[[run.clean_up]]` | 20 commands |
| *Commands an agent may run* | `commands` | 50 commands of one line, each of 200 bytes at most |
| *Variables passed on* | `variables` | 50 names, each of 100 bytes at most: letters `A` to `Z` and `a` to `z`, digits and `_`, with no digit first. The values stay in the terminal that the run works in |
| *Files copied into a run's tree* | `copy` | The rules of [the list itself](#give-a-tree-the-files-git-does-not-keep) |

In the first four parts each command has a name of 60 characters at most, which no other of the same part has, and a
command of 1,000 bytes at most. The command can have several lines, and no control character besides their ends, so no
tab. No list holds the same row twice.

- **What the form does not show.** When anything in a part is beyond these bounds, when a check is made by [a
  program](#have-a-program-judge-the-work), or when a command says `on`, the form says of the whole part *The file sets this in a way that this form
  does not show*, and leaves it as it is. Change that part in the file. The other parts can be changed all the same.
- **What stays in the file alone.** Whoever has the code does not reach the rest of `run.toml` with it either, such as
  the views, `[run.ci]`, `[run.labels]` and the limits. The commands that the steps of a
  [pipeline](#give-runs-an-order-of-their-own) bring lie in the file of the pipeline, which has [a form of its
  own](#change-pipelines-from-the-browser). The [variables
  and tool servers of agents](#change-what-agents-are-given-from-the-browser) and the [worktree
  pool](#change-the-worktree-pool-from-the-browser) have forms of their own, with the same code.
- **What is written.** Only the parts you changed. A row you move takes the comments beside it, right above it and
  between its lines along, and a row you remove takes them away with it. When you remove the last row of *After the
  work* or of *Files copied into a run's tree*, `clean_up` or `copy` leaves the file too, with the comments beside it
  and right above it, so that an older yw can read the file again. Every other comment stays. The listener prints a line
  that names the parts that were changed, such as `checks, copy`, and never a command.
- **For which runs.** Those that begin next, also the ones you start in a terminal. A run that is just starting while
  you save does not begin when such a change would be in its way, and says *The run settings changed while the run was
  starting*: start it again.
- **Signs you do not see.** The form says so at a row that holds characters which are not shown or which change the
  order of the others: *There are signs here that you do not see*. Such a row can read as another command than the one
  that runs.

**The code** is a new one each time the listener starts: 16 letters and digits, made of 80 random bits.

- It is in the memory of the listener and on its terminal, and in no file, log or environment of a process. No option,
  variable or file sets it.
- The page keeps it in its memory alone. Reload the page, and it asks for the code again. When the listener was started
  again, the page asks for the new one.
- `yw run listen --commands-from-browser` does not start when its output is not a terminal, as in a service, under
  `nohup` or in a pipe. It exits with status 2 and says *The code that opens the commands, the worktrees, the project
  and what agents are given on this machine is shown in a terminal alone*. Without the option it starts there, and shows
  no commands in the browser.
- To make a code worthless, end the listener and start it again.

**When a run is in the way**, nothing is written at first. The form names the runs that are not over and would not end
as they should, and offers *Save anyway*:

- *These runs compare the commands with those they began with.* A change of the commands around the work, of `commands`
  or of `variables` is in the way of every run that began with something else than the file then says. When you save
  anyway, a run at work that comes to publish meanwhile ends without a pull request, and putting the commands back does
  not have it go on. An interrupted run, or one that waits for you, goes on once the commands are again what it began
  with. In both cases the work stays on the branch of the run. See
  [what a run does after such a change](#follow-the-checks-on-the-pull-request).
- *An older yw leads these runs.* `[[run.clean_up]]` and `copy` are in the way of no other run, as each keeps those it
  began with. When one of them first comes into the file, it is in the way of a run at work that yw 0.9.0 or older
  leads, which cannot read the file then. Such a run also ends without a pull request when it comes to publish.

When another run came into the way since you were told, the form names all of them again before it saves. A change that
gives every run back what it began with is in the way of none, and is saved without a question. The terminal names the
runs that a change was saved despite.

**When something does not work:**

| The page says | What it means, and what to do |
|---|---|
| *The worktrees, what the agents get and the commands of this machine are changed in its files.* | The listener runs without `--commands-from-browser`. End it, and start it with the option. A yw that does not know the option is too old: run `yw self-update` first. |
| *This browser cannot seal what it sends from a page without HTTPS* | Open yw at an address that begins with `https://`, or at `localhost`. |
| *This is no code.* | A code has 16 letters and digits, and never `0`, `1`, `I` or `O`. |
| *Not this code.* | The terminal says it too, once a minute at most, and shows the right code again. |
| *The command there was started again, so its code is another one.* | Type the code that stands in the terminal by now. |
| *Not saved. The file changed after you opened it.* | Somebody changed the commands meanwhile. What you typed stays, and what the file says now stands beside it. Look it over and save again. |
| *It is not known whether this was saved.* | The machine did not say what became of the change. See that the machine listens, type its code when the page asks for it, and press *Look again*. |
| *Not saved. The file there is a link*, or *The machine could not make the change* | As for [the other form](#change-how-runs-work-from-the-browser). |

yw 0.9.0 and older refuses a `run.toml` with `copy` or `[[run.clean_up]]`. The form says so before you save the first of
them: update every yw that works in the checkout first.

#### Take the commands of the project in the browser

*Look at the project…* at a machine in the web *Settings* does there what [`yw
init`](#have-the-run-settings-made-for-you) does in a terminal: it shows which commands of the project would judge the
work of a run, and writes those that you tick into `run.toml`. The code is that of the commands. Start the listener as
[above](#change-the-commands-of-runs-from-the-browser), with `--commands-from-browser`. It then also starts in a
checkout that has no `run.toml`, except in a worktree of a bare repository. Such a machine takes no run until you save
the first settings.

1. In the web *Settings*, under *My machines*, press *Look at the project…* at the machine. When the page asks for the
   code, type it and press *Open*.
2. Go through *Checks* and *Before the work*. What yw would take is ticked. Under each command you see where the project
   names it, what the script behind it does, and whether its program is missing on that machine.
3. Tick a command to take it. You can change it in its field: it then counts as your own. Where the project does not
   decide between several, press the one to take. *Add a check of your own* adds what the project does not name.
4. Read *What changes in .git/yw/run.toml*, and press *Save*.

The rules are those of `yw init`: what is ticked, what is proposed again when the project changes, and that no row is
removed. Both keep your answers in the same `init.toml`, so what you leave out here is not proposed in the terminal
either. What differs:

- **The look takes 10 seconds at most**, and that of `yw init` 20. When the time is up while files are read, the form
  opens all the same, and names those left under *Not looked at, or not known*.
- **It starts no extension and no check.** For these use `yw init --extension` and `yw init --run-checks` in the
  terminal.
- **It writes no `.yw.toml`.** The checkout of a machine that listens is led to its project already.
- **Runs in the way** are named as in the form of the [commands](#change-the-commands-of-runs-from-the-browser), with
  *Save anyway*.

| The page says | What it means, and what to do |
|---|---|
| *The machine could not look at its project: Git failed there, or took too long.* | Git did not name the files within 10 seconds, or failed. The terminal of the listener says more. Put it right, or run `yw init` there. |
| *What was left out there before cannot be read, so nothing is taken from here.* | `init.toml` beside `run.toml` is damaged. The terminal of the listener says how. Put it right, or remove it: yw then goes by `run.toml` alone. |
| *There is more in this project than an answer to this page holds.* | Run `yw init` in the checkout. |
| *No run can begin until .git/yw/run.toml names the branch.* | Your clone does not say which branch work begins from, and there is no remote `origin` to take one of. Save. Then write the line that the page shows into `run.toml`, under `[run]`, with the name of your branch. |
| *Not saved. The project or its settings changed after you opened this.* | What you chose stays, beside what the project proposes now. Look it over and save again. |
| *Not saved. The file is written in a way that only you change.* | Put the rows that the page shows into `run.toml`. Where the part has a row with the same name already, change its `command` and add no second one. |
| Anything else | As for [the commands](#change-the-commands-of-runs-from-the-browser). |

#### Change what agents are given from the browser

The [variables and tool servers of agents](#give-an-agent-variables-and-tool-servers) are changed in the browser with
the same code as the commands. Start the listener as [above](#change-the-commands-of-runs-from-the-browser), with
`--commands-from-browser`: without it there is no button for this. In the web *Settings*, under *My machines*, press
*Agent tools…* at the machine, type the code and press *Open*. The form shows the values of the variables as plain text,
passwords too. It changes these parts of the checkout's `.git/yw/run.toml`:

| In the form | In `run.toml` | Bounds of the form |
|---|---|---|
| *Tool servers* | `[[run.tool_servers]]` | 10 servers |
| *A program*: *Program* and *Arguments* | `command` and `arguments` | 20 arguments, one on each line |
| *An address*: *Address* and *Headers* | `url` and `headers` | 10 headers, each with the name of a variable |
| *What each agent gets*: the names and values | `environment` of the agent's profile | 30 variables for each agent, a value of 4,000 bytes at most |
| *What each agent gets*: the ticks at *Tool servers* | `tool_servers` of the agent's profile | Only for an agent that does the work |

A program, an argument, an address and the name of a header have 1,000 bytes each at most, the name of a variable 100
bytes, and all of it together 64 KiB. The rules of [the settings themselves](#the-rules-of-these-settings) hold too.
*Work* and *Review* stand for the agents of `[run]`. Below them is each profile with the agents it names. A role that a
profile does not name has what the agent of `[run]` has.

- **What the form does not show.** When the tool servers, or the variables of one agent, are beyond these bounds, the
  form says that they *are more than this form holds*, and leaves them as they are. The rest can be changed all the
  same. From an agent you can then take a tool server away, and give it none.
- **An agent whose program takes neither.** The form says so at the agent, as in *takes no variables*. What the file
  gives it all the same can only be removed.
- **What is written.** Only what you changed; the comments and the order of the rest stay. When the last variable or
  tool server goes, its key leaves the file too, so that an older yw can read it again. The listener prints a line that
  names what was changed, `tool servers` or `variables of agents`, and never a name or a value.
- **For which runs.** Those that begin next, also the ones you start in a terminal. A run that began before keeps its
  variables and tool servers, but [reads the values anew](#a-run-that-already-began).

**When a run is in the way**, nothing is written at first. The form names the runs and offers *Save anyway*:

- *An agent of these runs has a variable that this change takes away, or empties while a header is sent with it.* A run
  at work ends and publishes as ever. One that was interrupted or waits for you does not go on until the variable is
  back in the file. Any value will do, unless a header is sent with the variable: then it cannot be empty.
- *An agent of these runs sends a header to a tool server* that the change removes, or gives another address or other
  headers. A run at work ends and publishes as ever. One that was interrupted or waits for you does not go on until a
  server with that address and those headers is back in the file, under any name.
- *An older yw leads these runs.* A run at work that yw 0.9.0 or older leads cannot read the file once the first
  variable or tool server is in it. When such a run comes to publish, it ends without a pull request, and its work stays
  on its branch.

Any other value, one more variable, and any other change of the tool servers are in the way of no other run.

| The page says | What it means, and what to do |
|---|---|
| *What .git/yw/run.toml says there cannot be used, or is more than this form holds.* | The terminal of the listener says which. A file that cannot be used is put right on the machine. One that gives agents more than 64 KiB is changed on the machine alone. |
| *The yw that listens there is too old to change this from here.* | Run `yw self-update` on the machine, then start the listener again. |
| *yw, git or the system goes by this variable, so no agent is given it.* | Its name is one of [those kept from agents](#the-rules-of-these-settings). Take another name. |
| *Write the name of a variable here, not its value.* | A header names the variable that holds what is sent. Put the value into that variable. |
| Anything else | As for [the commands](#change-the-commands-of-runs-from-the-browser). |

#### Change the worktree pool from the browser

The [pool of worktrees](../README.md#worktree-pools) that the checkout lends is made and changed in the browser with the
same code as the commands. Start the listener as [above](#change-the-commands-of-runs-from-the-browser), with
`--commands-from-browser`: without it there is no button for this. In the web *Settings*, under *My machines*, press
*Worktrees…* at the machine, type the code and press *Open*. A code that opened one of these forms opens the others as
well, until you reload the page. The form changes the table `[worktrees]` of the checkout's `.git/yw/worktrees.toml`:

| In the form | In `worktrees.toml` | What the form takes |
|---|---|---|
| *How many worktrees* | `count` | 1 to 32 |
| *Make one ready* | `prepare` | A command |
| *Bring one back* | `reset` | A command |
| *Stop what one left running* | `idle` | A command, or nothing |
| *After how long* | `idle_after` | A time above zero, such as `45m` or `1h30m` |
| *Folder* | `root` | A directory outside the checkout, as told below |
| *Names begin with* | `prefix` | Small letters, digits, `.`, `_` and `-`, a letter or a digit first. With its number a name has 64 characters at most |
| *Begin from* | `base` | One branch or commit, without spaces and without `-` at its beginning |

The README tells [what each key does](../README.md#worktree-pools). There is no pool without the first three. The
commands run as you, with the environment of the process that starts them: `variables` of `run.toml` does not limit it.

- **An empty field** is a key that is not in the file. Its default holds, and the form names it at the field. When you
  empty a field, its key leaves the file with the comments beside it and right above it. Every other comment stays.
- **What the form does not show.** A text of more than 1,000 bytes, or with control characters, is said to be set *in a
  way that this form does not show*, and stays as it is. A command can have several lines. Change such a field in the
  file. The others can be changed all the same.
- **Where the folder can lie.** Outside the checkout, and not around it either, also where links lead. Inside the
  checkout, Git would list the worktrees as untracked files of it, and whatever goes through the whole checkout, such as
  a search, would go through each of them too. A relative path is taken from the checkout. yw has to be able to write in
  the folder, or, when it is not there yet, in the one above it, which has to be there.
- **When `idle` runs.** Only where a schedule runs [`yw worktree upkeep`](../README.md#worktree-pools).
- **What is written.** Only the keys you changed. The listener prints a line that names them, such as `count, prepare`,
  and never what they say. Beside the file, `worktrees.toml.changes` holds a random name for each of
  the last 16 changes.
- **To work without a pool again,** take the table `[worktrees]` out of the file on the machine, once no run works in a
  worktree of it. The form does not do that.

**The first pool of a checkout** is in the way of the runs that work in trees of their own, since with a pool every run
works in a worktree of it. Nothing is written at first. The form names the runs that are not over, also those that wait
with an open pull request, and offers *Save anyway*. When you save anyway:

- A run at work that comes to publish while there is a pool ends without a pull request. Its work stays on its branch.
- An interrupted run, or one that waits for you, does not go on while there is a pool. It goes on once the settings are
  again what it began with, so once the pool is taken out of the file.

A run that is just starting while you save does not begin: start it again. When you choose how many worktrees there are,
count that a run also [keeps its worktree while it waits](#follow-the-checks-on-the-pull-request), and that your
sessions and their agents take worktrees of the same pool.

**After you save,** the listener has the worktrees prepared where that is needed. A run takes only one that is ready, so
wait for the first before you start a run.

- **When.** After you made a pool, gave it more worktrees, another folder or another prefix. Also after a change of
  `prepare`, `reset` or `base` while not all worktrees are ready. Those that are ready stay as they are: `reset` brings
  each to the new `base` when somebody takes it.
- **One at a time.** What you change meanwhile holds from the next worktree on. The one that is being prepared at that
  moment is finished as the file said before, and counts as ready: `yw worktree prepare <name>` prepares it again. Once
  the preparation ends, one more follows for those that are not ready yet.
- **When the listener ends,** the preparation that runs goes on. The one that was to follow it does not begin, and no
  terminal says how it went. `yw worktree list` shows which worktrees are prepared.
- **What the page says.** How many are ready, such as *Ready so far: 1 of 2*. It asks again every 10 seconds while the
  form is open or was just saved. It does not say why one is not ready.
- **What the terminal says.** How many are ready, and for one that is not, the reason and the file with what its command
  printed:

```text
A pool of worktrees was made here from the browser: count, prepare, reset. Every run that starts from now on works in one of them, from this terminal too. Its worktrees are being prepared.
1 of 2 worktrees of the pool here are ready. worktree2 could not be prepared: its prepare command failed with status 5; its output is in …/logs/worktree2.log.
```

**While somebody holds a worktree,** nobody takes it from them:

| Change | While a worktree of the pool is held |
|---|---|
| `prepare`, `reset`, `idle`, `idle_after`, `base`, more worktrees | Saved |
| Another folder or another prefix | Refused, whichever worktree it is |
| Fewer worktrees | Refused when it is one of those that would go, which are the last ones by number |

The form then says *Not saved. Worktrees are in use.* It names each worktree, who holds it and the command that releases
it, such as `yw worktree release worktree1`. Run that only when nobody works in the worktree any more. A run holds its
worktree too while it asks you something or waits for checks: have it go on to its end, or stop it with `yw run stop`.

Both the server and the records of this machine are asked who holds a worktree. When the server does not answer within 3
seconds, a change of the second or third row is not made.

When only this machine still names a holder, `yw worktree release` says that nobody holds the worktree
(`worktree_not_held`) and forgets that record. Save once more then.

Whoever already waits for a worktree, with `yw worktree take --wait` for example, gets one of the pool as you saved it,
made ready by the commands you saved.

Change the folder or the prefix, or take worktrees away, while no run or session begins. Whoever takes a worktree at
that very moment can still get one of the pool as it was. Their work is not lost, since that worktree stays where it is,
but the pool does not know it.

**The worktrees of the pool as it was** are never deleted by yw. After a change of the folder or the prefix they stay in
the folder they were in, also one that was still being prepared. The terminal names that folder, and so does the page,
unless the answer to your change did not reach it. When you set the folder and the prefix back, those that
were prepared are ready again. After a change to fewer worktrees the others stay beside those of the pool: nothing names
them when you save, but `yw worktree upkeep` does. To remove one, in the checkout on the machine:

1. Look for work that nobody saved. `<worktree>` is a path that the first command prints:

   ```sh
   git worktree list
   git -C <worktree> status --short --ignored
   git -C <worktree> log --oneline HEAD --not --branches --remotes
   ```

   The second command lists changes and new files, and with `!!` the files that Git ignores. The third lists commits
   that no branch holds: `git -C <worktree> branch <name>` keeps them.
2. Stop what `prepare` started for this worktree, such as containers. yw does not run `idle` for it any more.
3. Remove it:

   ```sh
   git worktree remove <worktree>
   ```

   Git refuses while the worktree holds changes or new files. It deletes ignored files, and commits that no branch
   holds, without a question.

**When something does not work:**

| The page says | What it means, and what to do |
|---|---|
| *What .git/yw/worktrees.toml says there cannot be used* | The form stays closed. The terminal says why, and so does `yw worktree list`. Put the file right on the machine, then press *Ask again*. |
| *Not saved. The file there is a link* | `worktrees.toml` or `worktrees.toml.changes` is a link, and yw does not write through one. Change the pool on the machine. |
| *Not saved. The machine could not make the change.* | The terminal says why. Beside a disk that takes nothing, it can be that the server did not say who holds the worktrees, that some lines of the file end as on Windows and others do not, or that the checkout names another project by now: start the listener again then. |
| *Not ready: 1 of 3 worktrees. None is being prepared now.* | Look in the terminal, or run `yw worktree list`, for the reason. Put the command right in the form, or, when the reason lies elsewhere, run `yw worktree prepare <name>` once it is gone. With `--all` those that are ready are prepared again too. |
| Anything else | As for [the commands](#change-the-commands-of-runs-from-the-browser). |

#### Change pipelines from the browser

The files that [describe the pipelines](#describe-a-pipeline) of a checkout are read and written in the browser with the
code of the listener, started with `--commands-from-browser`: without it there is no button for this. In the web
*Settings*, under *My machines*, press *Pipelines…* at the machine, type the code and press *Open*.

The list shows every pipeline of the checkout, those that come with yw too, and why no run can follow one that breaks a
rule. *New pipeline* begins one with no steps or as a copy of another. Nothing is written before you press *Save*.

One that is open can be seen in three ways:

- **Graph**: the steps from the top down, with what leads to each. Choose what a step comes to, and which files the work
  changes, to see which steps a run takes, which it leaves out and why, as `yw run pipelines try` tells it.
- **Steps**: the fields of each step. What you change goes into the text that is there: its comments stay, and so does
  every step you did not touch.
- **Text**: the file itself.

How it works:

- **The machine reads every draft.** A moment after you stop typing it reads the draft by the rules a run goes by, and
  the page shows what it said. Steps and text are made of that one reading. *Steps* opens from a text only once a run
  can follow it.
- **What is written.** Only the file of that pipeline, in `.git/yw/pipelines/`. A draft that no run can follow is not
  written. The pipeline `feature` cannot be changed. Saving `plan-first` makes a file that takes the place of the one
  that comes with yw.
- **Versions.** The text that was there before and the one you saved are kept beside those that runs began with. *Take*
  puts an earlier text into the form.
- **When somebody else changed the file meanwhile**, nothing is written. The form keeps what you have, and *What saving
  changes in the file* compares it with the file as it stands by then.
- **Which runs follow it.** Those that begin after you saved. A run at work keeps the description it began with.

| The page says | What it means, and what to do |
|---|---|
| *No run can follow this: …* | The rule that the draft breaks, in the words of `yw run pipelines`. Put it right, and wait for the line to change. |
| *The machine did not say what this would be.* | No answer came, or the machine could not read its pipelines. The reason stands behind it. Press *Ask again*. |
| *The pipelines there cannot be read.* | `yw run pipelines` on the machine says what is wrong. |
| *This is too long to be told here.* | The answer is longer than one that passes through the server. Use the file or `yw run pipelines` on the machine. |
| *Not saved. The file there is a link, and yw does not write through one.* | Put a file in its place on the machine. |
| *The yw that listens there is too old to change this from here.* | Run `yw self-update` on the machine, then start the listener again. |
| Anything else | As for [the commands](#change-the-commands-of-runs-from-the-browser). |

#### Who can start a run on your machine

While `yw run listen` runs, whoever is signed in to the web pages as you can start, stop and resume runs in that
checkout, and have it listen no more. They can have a run bring its base in, [publish the work it left, give its pull
request another base, or go on from commits that others pushed](#settle-a-run-and-its-pull-request-that-went-apart).
They can [delete the work of a run](#delete-the-work-of-a-run) that is over, also commits that are nowhere else. They
can read all that the programs of your runs printed, the names of the files in the checkout and in the worktrees of your
runs, the pictures you sent to their agents, and the open pull requests and the branches of the repository. They can
have a worktree opened for a run and removed again, which copies the files of `copy` and runs the commands of
`[[run.prepare]]` and `[[run.clean_up]]`. They can have [changes checked together](releases.md#check-from-the-browser)
by a scenario of your `release.toml`, which runs the code of those branches, and read what the checks printed. They can
propose what passed, write notes on the items of the changes that break a candidate, remove its record, and publish one
that was approved, as far as the project lets you publish. They cannot approve what the project does not let you
approve. They can read and change the settings that [the form *Change…*
shows](#change-how-runs-work-from-the-browser), and such a change holds for every run you start after it, in a terminal
too. To open the forms that show and change the commands of `run.toml`, the variables and tool servers of agents, and
the worktree pool, they need the code of the machine's terminal as well (see [What the code of the terminal
protects](#what-the-code-of-the-terminal-protects)). Your yw token is enough to sign in there, and it lies in the
credential store of every machine you ran `yw login` on. No other member can do it, an admin included, unless they have
a token of yours. An admin can make a new token for you with `yw admin token rotate`, and whoever operates the server
can change its database.

A request to start a run carries no command and no path. It names the item and the checkout, and can choose only this
for its run:

- areas to add;
- the base, a branch of the remote that your `run.toml` names;
- [the work to begin from](#begin-a-run-from-work-that-is-there-already) in place of a base: a pull request of the same
  repository with the commit it showed, or another run of yours on that machine;
- the name of the new branch, and whether its pull request opens as a draft;
- a profile that your `run.toml` describes;
- a pipeline, which comes with yw or lies in a file of that checkout. Whoever is signed in as you can choose one of
  yours that has no review.

It can also give two consents, each for that one run, and no setting of the machine takes them back:

- **to push to the branch of a pull request that somebody else opened;**
- **to run the code of a fork on this machine, with your rights.** Whoever is signed in as you can have code from
  outside your repository executed here. Read [what that lets the code do](#in-a-pull-request-from-a-fork).

A request also has a digest of what the item said to whoever asked. It can only stop a start: an item that says
something else by then is not started. The item's title and text reach the agent as they do with `yw run`. So do the
title, the text and the changes of the pull request that a run begins from.

Every other request names a run by its key. One for another base names a branch too, and one to go on from commits of
others names the commit. An ask for an output names the run and the number of the output, one for a worktree names the
run alone, and one to delete commits that are nowhere else names the last of them. The machine finds the files and the
paths itself.

A change of the settings with *Change…* carries no command and no path either, and needs no code. A program is one that
yw knows how to run, by its name in `run.toml`. A model and a reasoning effort are words of letters, digits, `-`, `.`,
`_`, `/` and `:`. The base stays on its remote, so work goes to no other repository. The files that are written, with
the code too, are always `run.toml`, `pull_request.md`, `worktrees.toml`, `init.toml`, `run.toml.changes` and
`worktrees.toml.changes` in `.git/yw`. The last two hold only the random names of the last 16 changes each. `init.toml`
is written by *Look at the project…* and `yw init`: it holds the commands that the project proposed, and which of them
you took. Beside them lies `run.toml.lock`, which is empty: by it a change and a run that begins wait for each other.
The text of the template reaches the implementer of every later run that fills it. The agent is told that a template
says how to describe the work and never what to do, but no program holds it to that. A change can turn `describe` on,
and the title of the item and the agent's account of the work then go into pull requests; in a public repository
everybody reads them.

Where your `run.toml` leads labels to [pipelines](#give-runs-an-order-of-their-own), a label of the item in yw or of its
issue chooses among the rows you wrote. Every member of the yw project, and whoever may set labels in the repository,
decides that way which steps a run goes through, and with which of your commands. They cannot start the run. The
issue's labels are read in the repository of that issue. Whoever files the item names the issue, and it can lie in any
repository. Where the settings of the project list its
repositories, a member can name only an issue of those; an integration, which files items with a token of its own, can
still name any.

Your token can also tell a run of yours something: up to 8,000 characters of instructions, which the agent follows where
they differ from the item, and up to 10 pictures with them. The agent is told that what a picture shows is data and no
instruction, but no program holds it to that. The words can also have the run begin a new session, or give the work to
the agent of `[run]` or of a profile, with the variables and tool servers of that agent, or go back to an earlier turn,
or have a reviewer look at the open pull request. They cannot name an agent or a reviewer that your `run.toml` does not
describe. A run that is at work hears them whether `yw run listen` runs or not. One whose pull request waits for you
hears them when it is resumed. You see them among the steps on the page of the run, not in `yw run log`. `yw run tell`
refuses to run inside a run, so that an agent does not instruct itself by mistake. That is no protection against a
program that reads your token and calls the server.

What a run may do is decided on the machine, by `.git/yw/run.toml` and the settings of the agent's program (see
[What an agent of a run may do](../README.md#what-an-agent-of-a-run-may-do)). Words said to a run change neither. Of the
six forms, *Commands…* and *Look at the project…* change the commands around the work: what prepares it, the checks and
what runs before the push. *Commands…* also changes those that an agent may run, and *Agent tools…* the programs that
are started for it as [tool servers](#what-a-tool-server-can-do). *Pipelines…* changes what the agent is told in each
step and the commands that judge a step. All four ask for the code.

To limit what can happen:

- run `yw run listen` only while you want runs from the browser, with `--at-once` as low as you need: it counts the runs
  of one project, so listeners of two projects allow twice as many;
- leave [`from_browser`](release-settings.md#candidatespublication) out of `release.toml`, so that candidates are
  published from a terminal only, or start the listener without the variables that publishing takes;
- give the listener `--commands-from-browser` only while you want to change commands, pipelines, what agents are given
  or the worktree pool from the browser, or have the project looked at or the machine checked there;
- keep `time` and `budget_usd` in `run.toml` at what one run may cost you: they hold for each run, not for all of them;
- read the terminal: every request the machine took has a line there, and so has every change of `run.toml`,
  `worktrees.toml` and the files in `pipelines`;
- if a token may have leaked, stop the listener and have an admin rotate the token (see [Rotating a
  token](#rotating-a-token)). That also forgets every request no run began for. A listener with a revoked token ends by
  itself. Look at `yw run status` for runs you did not ask for, and at `run.toml`, `init.toml`, `pull_request.md`,
  `worktrees.toml` and the files in `pipelines` for changes you did not make: a new token takes none of them back.

#### What the code of the terminal protects

The code of `yw run listen --commands-from-browser` keeps the forms *Commands…*, *Pipelines…*, *Look at the project…*,
*Agent tools…* and *Worktrees…*, and what *Check this machine…* finds, from whoever has your token and nothing more:
somebody who got the token elsewhere, or a program of an agent that reads files and uses the network but writes nothing
outside its tree. Without the code they can neither make a change of their own nor read what the forms show. What passes
between the page and the machine is sealed, and shows only its time and its length.

Whoever has both your sign-in and the code reads the value of every variable that `run.toml` gives an agent, passwords
too. A password that stays in the terminal and is only named in `variables` is in no form.

The commands and the tool servers are no secret all the same, so write no password or key into a command, an argument or
an address:

- The steps of a run show each command its agent ran, and the agent is told to run the checks and may run those of
  `commands`. The steps name the tool servers too, with what the agent asked of them and what they answered. Whoever is
  signed in as you reads the steps, and the output of the programs of your runs too.
- A program that reads the files of the machine can read `.git/yw/run.toml` and `.git/yw/worktrees.toml` there. The code
  keeps it from changing what stands there, not from reading it, the values of variables included.

The code does not protect from:

- **A program that works with your rights**, such as a check, a tool server, or a command an agent may run. It can write
  `.git/yw/run.toml` and `.git/yw/worktrees.toml` itself, without any code.
- **Whoever operates the server.** The server sends the page into which you type the code, and can send another script
  with it. Type the code only at a server you trust with your machine.
- **A program that sees your screen or your terminal.** The code stays in what was scrolled away, in `tmux` and `screen`
  too.
- **Somebody with your token who gets in the way.** They can send asks of their own and answer in place of the machine,
  so that a form does not open or a change does not arrive. They cannot write a change of their own. They can hold back
  one of yours and pass it on later, as long as that listener runs. Once the page says that a change was not saved, the
  machine does not make it any more. When you closed the page before it told what became of a change, open the form again
  and look, or start the listener again: that ends every change it did not make yet.

### Require evidence before a push

In addition to the required `[[run.checks]]` entries, the following optional stages accept named shell
commands. Replace the example paths with trusted programs installed outside the checkout.

```toml
[[run.prepare]]
name = "Prepare the test environment"
command = "/opt/widgets/bin/prepare"

[[run.before_push]]
name = "Verify review and documentation"
command = "/opt/widgets/bin/check-evidence"
```

Preparation runs after the claim in the assigned tree. It can repeat after interruption. Make it safe to
run twice and leave the Git tree clean. The regular checks run there after the implementation commit.
The last stage runs outside that tree in a private records directory. The verifier receives `YW_RUN`
and `YW_CHECKED_SHA`. Have it consult trusted records for that exact run and commit and exit nonzero if
a required result is absent, stale or unsuccessful. A successful command is only as reliable as its
verifier. An independent process review, a documentation check and a journal entry each need their
own evidence if required by the project.

The last stage can repeat as well. A run that was cut off before its pull request was there asks again when you resume
it. The commit can be on GitHub by then. If the stage refuses it, or a limit ends the run, there is no pull request.
`yw run status` and the reason on the page then name the branch and the commit that stay on GitHub. yw does not delete
that branch: do it there, if nobody needs it.

### Have a program judge the work

A required check is a command, or a program that is plugged in. A command says by its status whether the work passes. A
program says which rule is broken and where, and the agent gets that to put right. It can also say that it had too
little to judge by, or that a person has to decide first. Then the run waits for you instead of passing.

One is built into yw, which [checks the licences of the files](#check-the-licences-of-the-files).
[Write a program that judges the work of a run](extensions.md) tells its author how to make another. To plug it in:

1. Install it in a folder outside the checkout and its worktrees. Then ask what it is:

   ```sh
   yw extension check /opt/widgets/licences/1.4.0/extension.toml
   ```

   This starts nothing of it. It prints its `id`, the settings that it takes, the variables that it needs, and whether
   it is a program or a module.
2. Add it to `.git/yw/run.toml`, and a check that names it. `extension` stands in the place of `command`:

   ```toml
   [[run.extensions]]
   manifest = "/opt/widgets/licences/1.4.0/extension.toml"
   variables = ["LICENCES_TOKEN"]

   [[run.checks]]
   name = "licences"
   extension = "example.licences"
   settings = { allow = ["MIT", "Apache-2.0"] }
   ```

   Leave `variables` out for a program that needs none.
3. Run `yw run preflight` in the checkout. It starts neither the program nor an agent. When something is in the way, the
   line of the checks says `blocked`, and the reason stands below it.

When such a program cannot be used, no run that changes the code begins, and nothing is claimed for one. `yw run listen`
refuses to start then, unless the checkout has a pipeline that [only answers](#end-a-run-with-an-answer). With one it
starts and says what cannot begin: whoever chooses that pipeline gets a run all the same.

**What the program may do.** It works as you, with your rights.

- It gets the variables that every run passes on, and of the others only those that its manifest names **and** you list
  in `variables`. No run that changes the code begins while the two lists differ. Neither `variables` of `[run]` nor
  what `environment` gives an agent reaches it.
- It lies outside the checkout, so an agent does not change the one that judges it by changing the files of its tree. yw
  refuses a manifest or a program in the checkout or in one of its worktrees, also through a link.
- A program that changes the work ends the run.
- yw does not keep it from the network or from your other files. Plug in only a program that you would start yourself.
- A WebAssembly module can do less, and `yw extension check` says when it is one. It reads the folder with the work,
  files that git ignores included, and gets the variables that you give it. It cannot write, reach the network or start
  a program.
- The other checks execute the agent's code as you, too. What that code does to files outside the tree, yw does not see
  unless it changes the manifest or the program's file.

**What a run does with the answer.**

| The program says | The run |
|---|---|
| The work passes | Goes on to the next check. |
| Rules are broken | Has the agent put them right, as after a command that failed. It takes a fix round. |
| It had too little to judge by, or a person has to decide | Is `held up` at once, and `yw run status` tells the reason or the question. |
| It failed itself, or its answer cannot be read | Calls it twice more, as after [status 75](#tell-a-failure-of-the-machine-from-a-failure-of-the-work), and is `held up` then. |

Once the cause is settled, `yw run resume <run>` makes all checks of that step again. The agent does not work again for
that, and no fix round is spent. The server keeps the reason and the question. A file in the records of the run, in its
tree or in your checkout is told there by its name, without the folders. Only you read them there: the other members see
that the run is `held up`, and not why.

To see what a program says without a run, call it in a checkout whose changes are committed. `settings.toml` holds what
`settings` of the check would, one key to a line:

```sh
yw extension call /opt/widgets/licences/1.4.0/extension.toml --settings settings.toml
```

It ends with status 0 when the work passes and 1 when it breaks a rule. [Call it on a
checkout](extensions.md#call-it-on-a-checkout) tells the rest.

**A run keeps the program that it began with.** yw notes the SHA-256 of the manifest and of the file of the program or
the module. When one of them is another by the time of a check, the run is held up. When it changed after the check and
before the push, the run ends without a pull request, and the work stays on its branch. `yw run resume` names the
program and its version.

- Install each version into a folder of its own, and change `manifest` when you want new runs to use it. As with
  every other change of the checks, let the runs under way end first.
- A library that the program loads can change without yw noticing.

In the browser, the *Checks* of [*Commands…*](#change-the-commands-of-runs-from-the-browser) cannot be changed while one
of them is made by a program: change them in the file.

yw 0.9.1 and older refuses a `run.toml` with `[[run.extensions]]` or `extension`, and does not read a run with such a
check. Update every yw that works in the checkout before you add the first.

### Check the licences of the files

The check `yw.headers` is a part of yw. It looks whether each source file names an allowed licence in one of its first
ten lines, after `SPDX-License-Identifier:`. Every yw that works in the checkout has to be newer than 0.9.1, because an
older one refuses a check with `extension`. The check needs no manifest and no `[[run.extensions]]`:

```toml
[[run.checks]]
name = "licences"
extension = "yw.headers"
settings = { allow = ["MIT", "Apache-2.0"], endings = [".rs", ".php"] }
```

Both settings are required:

- **`endings`** says which files it looks at, by the ends of their names. It looks at the files of the commit, and at no
  others in the folder, such as installed libraries.
- **`allow`** names the licences. `MIT OR Apache-2.0` in a file is allowed when `allow` holds just that.

A file that names no licence, or one that is not in `allow`, goes back to the agent. When the work has no file with one
of the endings, the run is `held up`, because nothing was looked at.

See what it says of your files before a run is judged by it. In a checkout whose changes are committed, with the two
settings in `settings.toml`:

```sh
yw extension call yw.headers --settings settings.toml
```

The check has a version of its own, which `yw extension check yw.headers` prints. A run is judged to its end by the one
that it began with. When you update yw to one with another version of the check, a run that began before cannot go on:
`yw was updated since the run began, …`. A check that is due while yw is replaced is not made, and the run waits for
`yw run resume <run>`. So let the runs of the checkout end before you update yw. Otherwise put the earlier yw back until
they are over, or stop them and start new ones.

### Give an agent variables and tool servers

An agent of a run gets [a fixed set of environment variables](../README.md#what-an-agent-of-a-run-may-do) and none of
your own tool servers. When its work needs more, name that in `.git/yw/run.toml`: a variable for a program it runs, or a
*tool server*, which gives it tools over the Model Context Protocol (MCP), for example to search a tracker. A tool
server is a program on your machine or an address.

1. Describe the tool servers, and give them to the agent in its profile. This is a whole file. Replace the example
   program and address with your own:

   ```toml
   [run]
   variables = ["DOCS_AUTHORIZATION"]

   [[run.tool_servers]]
   name = "tracker"
   command = "/opt/widgets/bin/tracker-tools"
   arguments = ["--read-only"]

   [[run.tool_servers]]
   name = "docs"
   url = "https://tools.example.com/mcp"
   headers = { Authorization = "DOCS_AUTHORIZATION" }

   [run.implementer_profile]
   environment = { LOG_LEVEL = "debug" }
   tool_servers = ["tracker", "docs"]

   [[run.checks]]
   name = "tests"
   command = "cargo test"
   ```

   The header `Authorization` is sent with what the variable `DOCS_AUTHORIZATION` holds. The file has the name of that
   variable and not its value.
2. Set the variable in the terminal in which you start `yw run` or `yw run listen`, before you start it. In bash
   and zsh, `read -rs` waits for the token, does not show it and keeps it out of the history. Type the token and press
   `Enter`:

   ```sh
   read -rs DOCS_TOKEN
   ```

   Then add the word that the address expects before it:

   ```sh
   export DOCS_AUTHORIZATION="Bearer $DOCS_TOKEN"
   ```

3. Make the file private, since a value in `environment` can be a password, and check the settings in that terminal, in
   the checkout:

   ```sh
   chmod 600 "$(git rev-parse --git-common-dir)/yw/run.toml"
   yw run preflight
   ```

   The first line says `Run settings verified (settings_valid)`, and the line of the `implementer` says `(verified)`
   after the name of its program. When either says `blocked`, see [When an agent does not get
   them](#when-an-agent-does-not-get-them). The preflight starts no tool server, does not look for its program and calls
   no address.

The next run has them. When its agent uses a tool, you see that in the steps of the run, under *What the agent does*.

#### The rules of these settings

| Setting | Rules |
|---|---|
| `name` of a server | Letters `A` to `Z` and `a` to `z`, digits, `-` and `_`; 40 characters at most, no two `_` in a row and none at the end. No two servers have the same name. |
| `command` or `url` | Each server has exactly one of them. `arguments` go with a `command`, `headers` with a `url`. |
| `command` | A program, started without a shell. A name alone is looked for in the directories that `PATH` names by a whole path, and a path that does not begin with `/` starts at the main checkout. |
| `arguments` | Texts, each given to the program as one argument. The relative path of a file in the main checkout [becomes its whole path](#what-a-tool-server-can-do). |
| `url` | Begins with `http://` or `https://`, and holds no name and no password. Without `https://` the headers are sent unencrypted. |
| `headers` | The name of each header, and the variable whose whole value is sent in it. A word such as `Bearer` is therefore part of the value. |
| `environment` | Names of letters, digits and `_`, no digit first, 100 bytes at most. Each value is a text in quotes on one line, and can be empty. |
| `tool_servers` of a profile | Names of servers that the file describes, none twice, and only in an `implementer_profile`. |

- **Nothing is replaced.** `${` in a program, an argument or an address is refused, and so is `~` at the beginning of a
  program: write the whole path. The value of a variable is given to the agent as it stands.
- **Variables that no agent is given**, in capitals or not:
  - those of yw, git, ssh and the loader of programs, which begin with `YW_`, `DIBS_`, `GIT_`, `SSH_`, `LD_` or `DYLD_`;
  - those a shell reads as it starts: `BASH_ENV` and `ENV`;
  - those that say who and where you are: `HOME`, `PATH`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `TERM`, `LANG`,
    `LC_ALL`, `LC_CTYPE`, `XDG_CONFIG_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME` and `XDG_RUNTIME_DIR`.
- **The variable of a header** comes from the `environment` of the agent or, when it is not there, from the terminal,
  and then `variables` has to name it. A variable that the agent's program gets for itself, such as its own key, does
  not count until you name it in one of the two: otherwise the address would be sent that key unasked.
- **Profiles.** `[run.profiles.<name>.implementer_profile]` takes both keys, and its `reviewer_profile` takes
  `environment`. A role that a profile names gets [nothing of what `[run]` gives
  it](../README.md#name-agents-to-choose-from).
- **A program with a setup of its own.** One that yw keeps apart from your own setup takes neither key, and a run whose
  profile gives it one does not start. See [What an agent of a run may
  do](../README.md#what-an-agent-of-a-run-may-do).
- **An older yw** cannot read these keys: [update it first](#give-a-tree-the-files-git-does-not-keep).

#### Who gets what

| | The agent of this profile | The other agent | The preparation, the checks and the other commands |
|---|---|---|---|
| `environment` of a profile | Yes, in all its work | No | No |
| `variables` of `[run]` | Yes, unless yw keeps its program apart | The same | Yes |
| `tool_servers` | While it does the work, fix rounds included | No | No |

- An agent that reviews, and one in a step that [only answers](#have-the-agent-answer-first), gets no tool server.
- When a variable is set in more than one place, `environment` wins over the terminal, and what yw sets itself wins over
  both.
- Everything that the agent starts sees its variables: the commands it runs, yw's hooks, and a tool server that is a
  program. A proxy that you set there is therefore the proxy of the hooks too.

#### What a tool server can do

**A tool server that is a program works as you, outside the limits of the agent.** It can do what you can: read and
change your files, use the network, and run `git push`. yw's hooks see what the agent edits, not what the server writes.
The agent calls every tool of a server it is given without a question to you. So give an agent only servers you trust,
and those that only read where that is enough.

The program is started in the tree of the run, where the agent can write over every file. So yw gives it whole paths,
each time it starts the agent:

| In the file | What is started |
|---|---|
| `command = "./bin/tracker-tools"` | The file of the main checkout. |
| `command = "sh"` | The program of that name in the first directory that has it, of those that `PATH` names by a whole path. A relative or empty part of `PATH`, such as `./bin`, leads into the tree and is passed over. When `PATH` has such a part and no other directory has the program, the run fails. |
| `arguments = ["tools/server.sh"]` | The file of the main checkout, when it has one there. The argument needs a `/` or a `.` in it to be taken for a path. |

Any other argument is given to the program as you wrote it, and what it then reads by a relative path comes from the
tree: a plain word such as `serve`, a directory such as `.` or `docs`, a path inside an option such as
`--config=tools/server.json`, and a file that the main checkout does not have. What a file of the checkout loads by
itself is not looked at either. Write whole paths wherever the program is to read a file that the agent must not write.

#### Where the values are kept

- **The value of a variable** is in `run.toml` when you write it into `environment`, and in the environment of the
  agent. yw writes it neither into the records of the run nor onto a command line. It passes the yw server only
  [sealed](#what-the-code-of-the-terminal-protects), when you open or save the form in the browser.
- **What the agent or a server prints is another matter.** An agent that prints a variable, or a server whose answer
  holds one, puts it into the output and the steps of the run, and the steps go to the yw server. The agent can also
  pass it on to the provider of its program.
- **A password** is better left in the terminal and named in `variables`, as in the file above: it is then in no file.
  The checks and the other commands of the run get it too. In `environment` only the one agent gets it, but it lies in
  `run.toml`.
- **The names of the variables**, and the name, program, arguments, address and headers of each tool server, lie openly
  in the records of the run on your machine. Write no password into them.

#### A run that already began

A run keeps the names of the variables and the tool servers it began with. One that you add or change later is for the
runs that begin next. [Another agent that you have go on](../README.md#follow-stop-and-pick-up-runs) with a run brings
its own.

The *values* stay the same while the run works, also when its agent mends what the checks on the pull request refused.
They are read again after your answer to a question, on `yw run resume`, and when you have a run go on with its open pull
request. A run that you resume while it waits for those checks reads them once its agent has work: a check refused the
commit, or you told the run something.

A new value in `environment` is found at each of these moments. One that you export in the terminal reaches only a `yw`
that you start after that. When a `yw` already waits there for your answer, stop it with `Ctrl-C`, export the variable
and start `yw run watch <run>`: the run waits meanwhile. A `yw run listen` has to be started again too.

When you remove a variable, a run at work ends and publishes as ever. One that was interrupted or waits for you does not
go on until the variable is back in `environment`, with any value. Only a variable that is sent in a header cannot be
empty.

A header goes only to the address that the file names for it. When you change the `url` or the `headers` of a server, or
remove the server, a run that was interrupted or waits for you, and that sends it a header, does not go on until the file
has a server with the old address and headers again, under any name. So a new token never reaches the old address. A
server that is a program, or that is sent no header, can change or go: the run keeps the one it began with.

The work of the run stays as it is meanwhile. To give up such a run, stop it with `yw run stop <run>`.

A run that is just starting reads the file once more before it begins. When a variable, a server that is sent a
header, or the value of a header is missing by then, the run does not begin and answers `run_policy_changed`. Put back
what the agent is to have, and start the run again. It works by the file as it is then: it names a header whose variable
has no value, but not a variable or a server that is gone.

`variables` under `[run]` is another setting: a change of that list, also of one name more for a header, stops [every
unfinished run](#follow-the-checks-on-the-pull-request) from publishing or going on. Make it when no run is under way.

#### When an agent does not get them

`yw run preflight` and `yw doctor` say what is wrong and start nothing but `git`: the reason stands under the line it is
about, in the words that `yw run <item>` and `yw run listen` would use. With `--json` it is in `why`, beside `status`
and `code`.
One fault of an agent is told at a time, and the options that its program does not take come first: put it right, then
run the preflight again.

| What you see | What it is | What to do |
|---|---|---|
| `Run settings blocked (invalid_run_settings)` | The file breaks a rule. | Read the line under it. It names the key, as in *run.implementer_profile: tool_servers names 'trackr': there is no tool server of this name*. |
| An `implementer` is `(blocked, header_variable_missing)`, and under it stands *Nothing would be sent in the header Authorization of the tool server docs*, and why: | The variable of this header has no value, so no run starts with this agent. | See the next three rows. |
| *the variable DOCS_AUTHORIZATION in environment of run.implementer_profile is empty* | An empty value in `environment` wins over the terminal. | Write the value there. For a run that has not begun, you can also remove the variable there, export it in the terminal and name it in `variables`. |
| *variables of run.toml names DOCS_AUTHORIZATION, and the terminal that yw was started in has none or an empty one* | The variable was not exported before yw started. | Export it in that terminal, with a value, and give the same command again: `yw run`, `yw run resume` or `yw run listen`. |
| *its agent has no variable of the name that stands there* | What stands in `headers` is named neither in `environment` nor in `variables`. It is not repeated, as it can be the secret itself, typed in the place of a name. | Write the name of a variable into `headers`, and name that variable in one of the two. |
| An agent is `(blocked, invalid_profile_options)`, and under it stands *environment is unsupported by the selected program*, or the same of `tool_servers` | The program takes no variables or no tool servers. | Remove the key from the profile the message names, or choose another program there. |
| *The run began with the variable LOG_LEVEL for its agent, and run.implementer_profile of run.toml does not have it any more; put it back there.* | The variable was removed after the run began. | Put it back into the table that is named, with any value, and resume the run. A variable that is sent in a header needs a value that is not empty. When the message names a whole profile, such as `run.profiles.night`, that profile was deleted: write the variable into `environment` of `[run.profiles.night.implementer_profile]`, or of its `reviewer_profile` when the reviewer had it. |
| *The run began with the tool server docs, which it sends a header, and run.toml has no server with the same address and headers any more; put them back there.* | The address or the headers of the server were changed after the run began, or it was removed. | Put a server with the old `url` and `headers` back, under any name, and resume the run. Or stop the run. |
| A run failed with *the tool server tracker cannot be started: no directory that PATH names by its whole path has its program* | No directory that `PATH` names by a whole path has the program. `PATH` also has a relative or empty part, which leads into the tree of the run, and yw starts no program from there. | Put the program into a directory that `PATH` names by a whole path, or write its whole path into `command`. Then start a new run. When you only take the relative part out of `PATH`, runs start, but the agent works without this server. A run whose pull request is open keeps the old `command`: for that one, only the directory helps. |
| A run failed with *the tool server tracker cannot be started: the whole path of its program or of a file among its arguments cannot be used* | The path of the checkout, or of a directory of `PATH`, has `${` or a character that is no text. | When it is the checkout, work in one at another path. When it is a directory of `PATH`, put the program into a directory whose path has neither, and name that one in `PATH` instead. Then start a new run. |
| In the steps of the run, *Connect the tool server tracker* failed: *The tool server did not connect. The agent works on without its tools.* | For example, the program did not start, the address did not answer, or it refused the header. yw does not tell the reason, since that can hold a password. The run goes on. | Start the program by hand with the same arguments, or call the address. Put it right, and stop the run if it cannot do without the tools. |
| The agent does not use a tool, and no step says that its server failed | The server may still have been connecting when the agent began: that is not told. | See what the [agent's program](hosts.md#running-a-host-unattended) does with a server that is slow to start. |

### Give a tree the files git does not keep

A worktree holds only what git keeps. A local configuration file that the checks read, or a folder of private
fixtures, is not in it. Name them in `copy`, and every tree a run works in gets them from the checkout:

```toml
[run]
copy = [".env", "fixtures/private"]
```

- A row is a path from the top of the checkout: a file, or a folder with all the files in it. A folder that holds no
  file is not made in the tree. The list holds 50 rows at most, each of 1,024 bytes at most, and no row twice. A row is
  refused when it is absolute, when it holds `\`, `:` or a part `.` or `..`, and when it leads into git's own
  directory. A row is a name and never a pattern: `*`, `[` and `]` in it stand for themselves.
- yw copies them each time it makes a tree ready, before the commands of `[[run.prepare]]`. A tree that `yw run tree`
  opens for you gets them too, as `run.toml` names them then. A file keeps the permissions it has in the checkout
  when yw opens it, less what a folder on the way keeps from your group or from everybody else: where the checkout's
  own folder, or a folder below it, does not let them through, the copy is closed to them too. Only these permissions
  are compared, not the group that a folder or a file belongs to, and no access list. The folders above the checkout
  are not looked at: one that is closed there closes the trees of a run as well, which lie beside the checkout, but
  not a pool of worktrees whose `root` is somewhere else.
- Only what git ignores is copied. A file that git tracks, or would take into a commit, is refused: have git ignore it
  first, in `.gitignore` or in `.git/info/exclude`.
- No link is followed, in the checkout or in the tree, and yw must be able to read every folder on the way to a file.
  A file in a submodule cannot be copied: it is refused by itself, as in *vendor/lib/key.pem: vendor/lib is a
  submodule*.
- A tree gets 1,000 files and 64 MiB at most.
- Name no path that the `prepare` command of the worktree pool writes. The run replaces that file with the one of the
  checkout and deletes it before it gives the worktree back, and the pool prepares a worktree only once.

When one file cannot be copied, no agent starts and the run fails with the reason, such as *files of run.copy cannot be
put into the tree: .env: it is not in the checkout*. yw looks at every row before it writes the first file, so the tree
then has none of them. Only a file that cannot be read or written when its turn comes leaves the other files in the
tree, for example because it, or a folder on the way to it, became a link since yw looked. A tree that is opened for
you gets the files that can be copied, its commands run, and it stays not ready with the same reason.

**An agent reads what is in its tree.** What it reads can reach the provider of its program, the pull request and the
item. Copy only files whose values are made for tests, and never a secret of production.

A run keeps the list it began with, so you can change `copy` while other runs work. yw 0.9.0 and older refuses a
`run.toml` with `copy`, `[[run.clean_up]]`, `environment` or `tool_servers`, and starts no run with it: update every yw
that works in the checkout first.

#### What keeps the copied files out of the work

- **Commits.** yw leaves the copied files out of every commit it makes, also when the agent offered them to git with
  `git add --force`.
- **A copy under another name.** yw knows a copied file again by its bytes. A new file elsewhere in the tree that holds
  exactly what a copied file holds, because the agent renamed its folder or made a copy of it, is left out of the
  commits like the copied file. When git does not ignore it at that place, the run ends as *Git ignores a copied file
  no more* says below. A file that git tracks already is another case: when the agent writes those bytes over it, yw
  commits the change like any other, and the check before the push stops the run.
- **A folder is wholly yw's.** In a tree, everything under a folder that `copy` names counts as copied: a file the agent
  adds there is left out of the commits too, and when git does not ignore it there, the run ends as the next point
  says. Have git ignore the whole folder, and name a folder only when none of the work belongs into it.
- **Git ignores a copied file no more.** The agent, a command of the checks or a merge of the base can change what git
  ignores. The run then ends after that step: *git does not ignore .env, and no commit takes what stands where run.copy
  puts its files, or holds what one of them holds*. Its commits are on its branch, without those files, and the message
  names the branch. The tree is given back. Have git ignore the files on that branch again and go on by hand, or start
  a new run. A command that also changed something else in the tree, or made a commit, ends the run as every command
  that changes the tree does, and the run keeps its tree.
- **Before a push.** yw looks at every commit of the work, also at those the agent or somebody else made past it. One
  that adds or changes a file at a copied path, or puts the bytes of a copied file into any other file, stops the push:
  *the commit 4f2a… adds or changes .env, with content that run.copy keeps out of every commit, so nothing was pushed*.
  The run fails and keeps its tree: take the file out of those commits by hand before anything is pushed.
- **When the tree goes.** yw deletes the copied files before it removes the tree of a run and before it gives a
  worktree of the pool back. From a worktree of the pool two more kinds of file go, each with the bytes of a copied
  file: one that git would take for new, because the pool would commit it to a rescue branch at the next take, and
  one that git ignores at a place that is new since yw copied the first file into the tree. A file that git would
  take for new is work and stays when the commit of the branch holds its content too. What stood in the tree before
  and git still ignores stays as well, such as a file that the `prepare` command of the pool wrote from the same
  bytes. When the files cannot be deleted from a worktree of the pool, the run keeps it, `yw run status` shows
  `cleanup pending`, and `yw run resume <run>` tries again.

The bytes are all that yw compares, so these stay outside the rule:

- A copy whose bytes changed, and what an agent wrote into another file from what it read. This is why only test values
  belong into `copy`.
- A copy that git ignores in a folder that it ignored as a whole before yw copied the first file, one that the agent
  wrote over an ignored file that stood in the tree before, one in a repository that was made inside the tree, one in
  a folder called `.git` that lies in a folder git does not ignore, and one in a submodule. No commit of the work
  takes it, but a worktree of the pool is given back with it.
- A copy that git ignores in a tree whose note a program changed. yw notes what stood in a tree in git's own
  directory of that tree, and a program that runs with your rights can write there. A note that such a program wrote
  is believed, and a tree whose note it took away counts as one that nothing was copied into. What stands at the
  note's place and is no file is not believed: nothing counts as having stood in the tree before then, and every
  copy that git ignores is cleared when the worktree is given back.
- The bytes of a copied file in a file that git stores in another form. Where the attributes of a path have git change
  the ends of lines or run a filter before it stores a file, a copied file that the agent wrote over a tracked file
  there is stored as other bytes, and the check before the push does not know them again.
- What yw copied earlier, once the file in the checkout holds something else. When you change a file of `copy` while a
  run is under way and the run copies it anew, the bytes it copied first are known nowhere, in a commit or in a copy
  that the agent made of them. The same holds for a file that the agent moved when its original in the checkout went
  away or can no longer be read. A file that yw cannot read is compared with nothing.

And these are taken for copies though they are none:

- A new file of the work that holds exactly what a copied file holds ends the run in the same way. An empty file never
  does, and neither does content that the commit of the branch already holds.
- A file with the same bytes that a command of `[[run.prepare]]` or a build wrote into a new folder that git ignores
  is deleted when a worktree of the pool is given back, also when the branch holds that content. So name no file in
  `copy` whose content is as common as an empty list.

A worktree of the pool that its run did not give back, because the process was killed and nobody resumed the run before
its hold ended, still has the copied files when the pool hands it to the next holder. Have the pool's own `reset`
command delete them if they must not stay there. The part of a file that yw was copying when it was killed is taken
away at the next take, before the pool rescues what the worktree holds.

Each time yw copies files into a worktree, it notes there by which paths of `copy`. So the next run that takes the
worktree deletes what the killed run copied, also when its own `copy` names other files or none:

- **A run that has files in `copy`** does it when it gives the worktree back. It deletes all that stands at the noted
  paths and at its own and that no commit holds, and every copy of those files that was put elsewhere since.
- **A run that copies no files** does it before it begins. It deletes all that stands at the noted paths and that no
  commit holds, and every other file that git does not track and that came after the first copy. When such a file cannot
  be deleted, the run does not begin its work, and says so with `run_copies_left`.

What stood at other places before the first copy stays in both cases.

### Clean up after a tree

The commands of `[[run.prepare]]` can start what outlives the tree: a service, a database of its own, a cache outside
the tree. Name the commands that take those away in `[[run.clean_up]]`. Replace the example path with a trusted program
installed outside the checkout.

```toml
[[run.clean_up]]
name = "Stop the test services"
command = "/opt/widgets/bin/stop-services"
```

A run starts them each time it lets go of a tree: before it removes its own tree, and before it gives a worktree of the
pool back. That is also so after a preparation that failed.

- `sh` runs them at the top of the tree, in the order of the file, with the environment and the `variables` that the
  commands of `[[run.prepare]]` get. The copied files are still there.
- All of them together have 5 minutes. A command that fails does not keep the next one from running, and no command is
  run again, also not after status 75.
- A failure keeps no tree. The terminal warns, *The clean-up command 'Stop the test services' failed (exit status: 3)*,
  and `yw run log <run>` has the same line.
- After the commands yw takes the tree back to its commit: what they changed, made or committed in it is gone, but
  for files that git ignores and for changes inside a submodule, which that step does not reach. A command that writes
  into a submodule takes its changes back itself. Then the copied files go, and then the tree.
- They run only when the commit of the tree holds all its work. A tree with changes that no commit holds is left as it
  is, and the log says *nothing cleaned up: the tree holds changes that no commit has*.
- A run that loses its hold on a worktree of the pool while the commands run takes nothing back there: another holder
  may work in it by then. The log says *the tree stays as it is: the run may not hold its worktree of the pool any
  more*.
- Ctrl-C or `yw run stop` ends the run, but not its clean-up: the terminal says that the run cleans up after its tree.
  A second Ctrl-C or `yw run stop` ends the commands, and the tree goes all the same. While they run, `yw run stop`
  waits up to 5 minutes and 10 seconds longer for the run to end.
- Until the commands end, the run is still held by its process. `yw run resume <run>` answers *Run r-4f2a… cleans up
  after its tree in process 4242; ask again when that is done.*
- A run uses the commands it began with, so you can change them while other runs work.
- Make each command safe to run twice. The same tree is cleaned up after again when its removal failed and the run is
  resumed.

`yw run log <run>` lists what each command printed as `clean-up: <name>`, among the outputs of `preparing`.
`yw run preflight` and `yw doctor` name the clean-up commands of the file beside its other commands.

If yw itself is killed while the commands run, look at the tree before you resume the run. What a command left there
counts as work that no commit holds, so nothing cleans up after the tree until you delete it.

#### A tree that was opened for you

`yw run tree <run> --close`, *Remove it* in the window of the item, and the removal of an opened tree once its run is
over also run the commands. These things differ:

- The commands are those of `run.toml` as it reads then. When the file is missing or cannot be read, the tree is removed
  and yw says that no clean-up command ran, and why.
- yw looks for your changes first. A tree that holds changes that are nowhere else stays, and no command runs.
- A tree that you locked with `git worktree lock` stays too, and no command runs: *The tree in … was not removed: it is
  locked.* Run `git worktree unlock <path>` and close it again.
- The tree is not taken back to its commit afterwards. A change that is in it after the commands, and that git does not
  ignore, keeps the tree: *changes appeared in it while the clean-up commands ran, and git does not ignore them*. Look
  at them there. When a command left them, delete them or have the commands leave none, and close the tree again.
- A tree that stays after the commands ran is not ready any more. `yw run tree <run>` and *Open the work here* prepare
  it again before you use it.

A command that fails keeps no tree here either. `yw run tree <run> --close` says which one failed, the window of the
item shows the same reason where the tree was, and the terminal of `yw run listen` has it too. The output is listed
among those of `opening its tree`.

### Run commands in another place

The commands that prepare and check the work usually run on your machine. A project can need another place for them: a
container with its version of PHP, or a machine with more memory. An *executor* is such a place. A program that is
plugged in makes it for a run, and the run gives it back.

yw brings none. [Two that are ready](environment-programs.md#two-that-are-ready) make a container, or a folder on
another machine. [Write a program that lends a place for commands](environment-programs.md) is for whoever makes
another.

1. Install the program in a folder outside the checkout and its worktrees, and have yw look at it:

   ```sh
   yw extension check /opt/widgets/places/container.toml
   ```

2. Name it in `.git/yw/run.toml`, describe the executor, and say `on` for each command that runs there:

   ```toml
   [[run.extensions]]
   manifest = "/opt/widgets/places/container.toml"

   [[run.executors]]
   name = "php"
   extension = "example.container"
   settings = { image = "registry.example.com/widgets/php:8.3" }
   needs = { isolation = "container", tools = { php = "8.3", composer = "2" } }

   [[run.prepare]]
   name = "install"
   command = "composer install --no-interaction"
   on = "php"

   [[run.checks]]
   name = "tests"
   command = "vendor/bin/phpunit"
   on = "php"
   ```

3. Run `yw run preflight` in the checkout. It starts no program, and lists what runs where: *executor php runs install,
   tests*.

Commands of `[[run.prepare]]`, `[[run.checks]]`, `[[run.clean_up]]` and of [a pipeline's own
steps](#give-runs-an-order-of-their-own) can say `on`. A command without it runs on your machine. One project can have
several executors. [The reference](run-settings.md#runexecutors) has every key.

- **The place is compared with `needs` before anything runs in it.** When it has another version, is kept apart less
  than `needs` says, or the program says nothing of it, the run is `held up` and tells what is missing. The command
  never runs on your machine instead.
- **The place gets the work as it is committed.** When git is told to overlook changes of a file, such as by `git
  update-index --skip-worktree` or in a sparse checkout, nothing is sent there and the run is `held up`. Files that git ignores, and those of `copy`, are not in it. Whether a
  command can ask git there depends on the program; in the two that are ready it cannot. What
  commands make there stays there between the checks of a run, and does not come back to your machine.
- **Preparation follows the place.** When it had to be made anew, the commands of `[[run.prepare]]` with the same `on`
  run there again before the next command.
- **A failure of the place is no verdict on the work.** When it does not answer, yw asks again after 1 minute, and once
  more after another 5. Then the run is [`held up`](#tell-a-failure-of-the-machine-from-a-failure-of-the-work). A
  command of `[[run.clean_up]]` runs once, and only where a place was ready.
- **The agent works on your machine.** It is told the names of the checks that yw makes elsewhere, and does not run them
  itself. A check that refuses the work takes a fix round, as always.
- **Variables.** A command there gets those that `variables` of `[run]` names, and those that yw sets. It does not get
  your `PATH` or `HOME`. The values go to the program on its standard input, and yw writes them down nowhere.
- **Runs share no place.** Each has its own, also when a worktree comes from the pool. The limits of the pool hold as
  they do without an executor.
- A check with an `extension`, the commands of `[[run.before_push]]` and of `[[run.views]]`, those of a candidate and
  those that judge the work of a comparison run on your machine. A comparison refuses shared settings in which `prepare` or `clean_up` says `on`.

#### Give a place back

A run gives its places back when it lets go of its tree, after the commands of `[[run.clean_up]]`. That has 2 minutes
of its own. When a place is not given back, the terminal warns and `yw run status` shows it:

```text
  The place yw-php-3f9a61c07b2e48d5 of the executor 'php' still stands. yw run resume r-4f2a… gives it up.
```

`yw run stop` and `yw run delete` try it once more too. yw gives up only what the run itself asked for, and notes a
place before it asks. So a place is known also when yw was killed while the place was made.

Keep the program in `[[run.extensions]]` until the runs that began with it are over: a run gives a place back with the
program that lent it, and with the `settings` that it was lent by.

yw 0.10.0 and older refuses a `run.toml` with `[[run.executors]]` or `on`. Update every yw that works in the checkout
first.

### Tell a failure of the machine from a failure of the work

A command can fail for a reason the work has nothing to do with: the machine ran out of memory, or a service the tests
need is down. Have the command exit with status 75 then (`EX_TEMPFAIL`). The run sends nothing back to the agent and
spends no fix round. It runs the command again after 1 minute, and once more after another 5. The waits count toward
`time`.

If the command exits with 75 all three times, the process ends and the run stays at the same step, with its worktree and
its claim. `yw run status` shows it as `held up`, with the command and the file that keeps what it printed. With `--json`
the `reason` is `held_up`. Settle the cause, then use `yw run resume <run>`: the run does that step again, and the work,
its checks and its review from before stay valid. To give the run up, use `yw run stop <run>`.

No process renews the claim or the hold on the worktree meanwhile. Two limits follow:

- The claim goes stale after `stale_after`, and `yw run resume` renews it. If another person took the item over, the run
  does not resume. A stale claim on a related item is not renewed: claim that item again first.
- A worktree from the pool stays with the run for 12 hours. After that, `yw run resume` answers `run_pool_lease_lost` and
  the run cannot go on. The commits it made stay on its branch.

This holds for `[[run.prepare]]`, `[[run.checks]]` and `[[run.before_push]]`. Any other status except 0 means that the
work does not hold. A command of `[[run.clean_up]]` is run once, whatever its status. A command of `[[run.views]]` is
run again this way only for a picture that is `needed` (see [When there is no picture](#when-there-is-no-picture)).

### Follow the checks on the pull request

By default a run ends its work when the pull request is open. With `[run.ci]` in `.git/yw/run.toml` it also waits
for GitHub's checks on the commit it published:

```toml
[run.ci]
timeout = "2h"                     # how long one commit is waited for (default 2h)
every = "30s"                      # how often GitHub is asked (default 30s)
required = ["tests"]               # checks that must have accepted the commit, beside every other that started
person = ["advisories"]            # checks whose refusal is yours to settle, never the agent's (default: none)
bring_in_base = true               # bring the base in when it has ended a refusal of person's checks (default false)
reruns = 1                         # how often refused and cancelled GitHub Actions jobs run again (default 0)
comment = "/deploy {commit}"       # said on the pull request once for each accepted commit (default: nothing)
```

The run reads check runs and commit statuses. A commit is accepted when at least one check has accepted it, none is
against it, each name in `required` has accepted it, and two reads in a row say so. Name in `required` each check that
starts late or only after another workflow. A check GitHub reports as skipped or neutral has not accepted the commit.
Leave the checks your workflow may skip out of `required`, or the run waits for them until `timeout`. It waits as long
when the commit has no check, or only skipped ones.

| What the checks say | What the run does |
|---|---|
| All accept the commit | Says `comment` on the pull request and waits for you. |
| One refuses it | Starts the refused jobs again up to `reruns` times. Then it gives the end of each job's log to the implementer as a fix round. The fix passes your own checks and the review again and goes into the same pull request. |
| Only checks named in `person` refuse it | Leaves the pull request to you, after the same `reruns`. Settle the cause, let the check run, then use `yw run resume <run>`. |
| Only checks named in `person` refuse it, and the base's newest commit passes them | With `bring_in_base`, brings the base into the pull request and follows the checks on the new commit. See below. |
| One refuses it and the agent finds nothing to change | Leaves the pull request to you. The commit is not sent round again. |
| One refuses it after the run gave its worktree back | Leaves the pull request to you. This happens when you resume after a stop, a timeout or a cancelled check. |
| Somebody changes the branch or the base, or merges or closes the pull request, while the agent works on a fix | Leaves the pull request as it is. The fix stays on the run's local branch. |
| One was cancelled, and none refuses it | Starts the cancelled jobs again, within the same `reruns`: GitHub also cancels a job that runs past its time limit. A job that you cancel is started again too. After that, leaves the pull request to you. Let the check run, then use `yw run resume <run>`. |
| One needs a person | Leaves the pull request to you. Let the check run, then use `yw run resume <run>`. |
| No answer within `timeout` | Leaves the pull request to you. Resume to wait again. |
| A refused job was to start again, and GitHub's answer to that was lost | Looks whether the job started. While that is not known, the old refusal does not count. When the job is still over after at least 10 seconds and three looks, it counts again. |
| The run was cut off just after it asked GitHub to start a job again | `yw run resume <run>` does not ask again. It looks whether the job started, as above. |
| The branch holds a commit the run did not push | Leaves the pull request to you, without a comment. |

A check can refuse a commit for a cause outside the work, such as a security advisory for a library that the base
already updated. To run the check again does not help then: GitHub runs it on the old merge of the two. With
`bring_in_base = true` the run compares the refusal with the newest commit of the base. If that commit passes each check
that refuses, and the pull request does not hold it yet, the run has GitHub merge the base into the branch, as its
button **Update branch** does. The run waits up to `timeout` for the checks on the new commit, and `comment` names that
one. If GitHub cannot merge the two, or the checks refuse the new commit, the run leaves the pull request to you: the
agent's worktree does not hold that merge. It also leaves it to you when the base has [the code of a fork that you did
not agree to](#work-that-has-the-code-of-a-fork-in-it). The checks named in `person` must also run on the commits of the
base. If the base gets the fix later, `yw run resume <run>` looks again.

With `bring_in_base` a run also opens its pull request when the base moved right after the push. The checks that GitHub
runs on the event `pull_request` judge the work merged with the new base. A check that runs on `push` judges the branch
alone, so name at least one `pull_request` check in `required`. Without `bring_in_base` such a run ends, and a new one
checks and reviews the work on the new base.

The run goes on with such a merge whoever asked GitHub for it, but only when GitHub signed it and it holds exactly what
Git on this machine makes of the two commits, without your merge drivers, attributes and rename settings. A merge with a
conflict that somebody settled, or with anything else in it, is a commit the run did not push. `bring_in_base` needs
Git 2.41 or newer.

`yw run resume <run>` follows `[run.ci]` as it reads now, not as it read when the run started. The other settings stay
those of the start. While other runs work, you can change:

- `[run.ci]` and the limits of a run;
- `pipeline` and `[[run.pipelines]]`;
- both agents with their profiles, `[[run.tool_servers]]`, and `[run.profiles]`: a run whose profile you deleted goes on
  with its agents. Only a variable that `environment` gave one of them, and the address and the headers of a tool server
  that is sent a header, have to [stay in the file](#a-run-that-already-began);
- `base`, `branch_prefix`, `[run.pull_request]` and the text of `pull_request.md`;
- `copy` and `[[run.clean_up]]`;
- `describe`, to turn it on.

They keep what these said when they started, except the values of variables in `environment`, which are [read again when
a run goes on](#a-run-that-already-began). Once you turn `describe` off, a run that began with it does not go on until
you turn it on again: its commits already bear the title of the item. When you have
[another agent go on](../README.md#follow-stop-and-pick-up-runs) with a run, that agent works as `run.toml` describes it
at that moment.

After a change of any other setting, a run at work that has not published yet ends without a pull request, and an
interrupted one does not resume until you take the change back: `yw run resume` answers `run_policy_changed`, and says
how the work goes on without the old settings. The [first worktree pool](#change-the-worktree-pool-from-the-browser) of
a checkout counts as such a change. A run that is just starting does not begin, with the same code: start it again. When
you [change the commands in the browser](#change-the-commands-of-runs-from-the-browser), the form names the runs at work
and the interrupted ones before it saves. If `run.toml` is not valid, the run does not resume. A mistake in `pipeline`
or `[[run.pipelines]]` alone stops only runs that have not begun. If `[run.ci]` is gone, a run that waited for the
checks is left to you.

`yw --json run status` says where the checks stand in `ci`: the `commit` they judge, the `outcome` of the last wait and
whether the comment is posted (`commented`). `outcome` is `accepted`, `refused`, `interrupted`, `timed_out` or
`other_commit`. It is `null` while the run waits, and after the wait was stopped: `state` tells the two apart.

`rounds`, `time`, `budget_usd` and `tokens` cover these fix rounds too. When one of them is spent, the pull request
stays open as it was last published. The run says why it stopped, and keeps an unpublished fix on the run's local
branch. A run stopped while it waits leaves the pull request to you as well.

`comment` is posted from the account `gh` is signed in with. It is one line and must hold `{commit}`, which becomes the
full commit SHA. Before the run posts it, it checks that the pull request is open at that commit and is not a draft,
and that your account has not said it there already. If GitHub refuses the comment, `yw run resume <run>` reads the checks
again and then retries it, without the agents. A comment can start a deployment or a release where a workflow of the repository listens for one. Set it only
when passing checks are all your project asks for that step.

The log text of a refused job goes to the agent. GitHub masks only the secrets it knows, so keep others out of the
logs. To start jobs again, to comment and to bring the base in, the account `gh` uses needs write access to the repository.

A run keeps its pool worktree while it waits. Count that when you size the pool.

### Give runs an order of their own

Usually one agent does the whole item, the required checks judge it, and another agent reviews it. A *pipeline*
describes the steps of a run and their order: for a bug a failing test first, for a large change a plan that you approve
before anything is changed, for a question an answer and no pull request. You choose it when a run starts, in the
terminal or in the browser, or by a label of the item.

Two pipelines are on every machine without a file. `feature` is the usual order. `plan-first` has the agent write a
plan, waits until you approve it, and then goes on with the work, the required checks and a review:

```sh
yw run <item> --pipeline plan-first
```

You describe any other pipeline in a file on your machine.

Whatever the pipeline says, these stay as they are: the required checks (`[[run.checks]]`) judge the last work, a
commit is published only after every judge that follows the last work passed it, the limits of `[run]` hold, and a
person merges. A pipeline without work commits and publishes nothing.

#### Describe a pipeline

Create the file on the machine that runs the work, as yourself, in the checkout:

```sh
mkdir -p "$(git rev-parse --git-common-dir)/yw/pipelines"
```

The file `bug.toml` in that directory describes the pipeline `bug`:

```toml
contract = 1
title = "A bug: a failing test first"

[[steps]]
name = "reproduce"
does = "work"
instructions = "Write one test that fails because of the bug. Change nothing else."

[[steps]]
name = "red"
does = "checks"
run = [{ name = "new test", command = "/opt/widgets/bin/new-test" }]
expect = "fail"

[[steps]]
name = "fix"
does = "work"
instructions = "Fix the bug so that the test passes. Leave the test as it is."

[[steps]]
name = "checks"
does = "checks"

[[steps]]
name = "review"
does = "review"
```

yw reads the file only where it lies in that directory itself: a link to it, or to the directory, is refused, because
what is elsewhere may be in reach of a branch. The name `feature` is taken. A file `plan-first.toml` takes the place of
the `plan-first` that comes with yw. When yw cannot use that file, a run that is to follow it is refused: yw does not go
back to its own.

Then look at what yw makes of it:

```sh
yw run pipelines
```

Example with `bug.toml`, another file that breaks a rule, and [labels that choose](#choose-the-pipeline-of-a-run)

```text
The pipelines of this checkout, from /home/alice/widgets/.git/yw/pipelines
  feature: Work, the required checks and a review
    work, checks, review
  plan-first: A plan you approve first
    plan (answer), agreed (approval), build (work), checks, review
  bug: A bug: a failing test first
    reproduce (work), red (checks), fix (work), checks, review
  text-only.toml cannot be used: step 'write': a step of checks comes right after each step that does work
Where the run settings lead, the first that fits
  an item labelled 'bug': bug
  an item labelled 'docs': text-only, which cannot be used: step 'write': a step of checks comes right after each step that does work
  every other item: feature
```

The command asks neither the server nor GitHub, and `yw --json run pipelines` gives the same as fields. There `file` is
`null` for a pipeline that comes with yw. For the programs, `yw run preflight` looks at both roles, whatever the
pipelines say.

| Field | What it says |
|---|---|
| `contract` | Required. The version of the rules the file is written for: `1`, or `2` when a step has `outcomes`, `when`, `attempts`, `when_changed` or `beside`, or one of its commands has `on`. A yw that does not know the version refuses the file |
| `title` | Required. What the pipeline is for, one line of at most 80 characters |
| `steps` | Required. 1 to 12 steps, in order |

The fields of a step:

| Field | What it says |
|---|---|
| `name` | Required. Unlike the other steps of the pipeline. Like the name of a pipeline, it is 1 to 40 lowercase letters, digits and `-`, and begins with a letter or a digit |
| `does` | Required. `work`: the implementer changes the files. `answer`: the implementer reads the files, changes none and answers in words. `approval`: you approve that answer, or say what to change in it. `decision`: you read that answer and [decide what follows](#decide-what-follows-yourself). `checks`: commands judge the work. `review`: another agent judges it |
| `instructions` | Required with `answer`, and with `work` where several steps do work; not for the other steps. What the agent is to do in this step, at most 4,000 characters. A step of `work` without it is the whole item |
| `run` | Only with `checks`. The commands of this step, each with a `name` (one line, at most 100 characters) and a `command`, and with `contract = 2` also [`on`](#run-commands-in-another-place). Without it the step has the required checks |
| `when_changed` | Only beside `run`, and with `contract = 2`. 1 to 20 patterns of files, such as `["web/**"]`. The commands run only [when such a file changed](#checks-for-some-files-alone) |
| `attempts` | Only with `checks` and `review`, and with `contract = 2`. 1 to 10. How many times this step may refuse the work of a run. The run ends [with the last of them](#end-a-run-that-one-judge-keeps-refusing) |
| `beside` | Only with `review` and with `checks` that have `run`, and with `contract = 2`. `true`: the step judges the work [at the same time as the step before it](#judge-the-work-in-two-steps-at-once) |
| `question` | Required with `decision`, and only there. What you are asked, one line of at most 200 characters |
| `outcomes` | Only with `answer` and `decision`, and with `contract = 2`. What the answer can come to: 2 to 6 words of your own, each written as the name of a step is. For a decision, which needs them, 2 to 4. [Later steps](#let-the-answer-choose-what-follows) are chosen by them |
| `when` | Only with `contract = 2`. The outcomes that lead to this step, by the step that has them: `{ triage = ["bug"] }`. A step without it is taken every time |
| `expect` | Only beside `run`. `"pass"` (the default): each command has to succeed. `"fail"`: each has to fail |

The order of the steps follows these rules:

- The first step does `work` or `answer`.
- Every `answer` comes before the first `work`, and an `approval` comes right after an `answer`.
- A `decision` comes after an `answer` and before the first `work`.
- A step of `checks` comes right after each step of `work`.
- The required checks, a `checks` step without `run`, come right after the last `work`. More steps of `checks` may
  follow.
- A step with `when_changed` does not come right after `work`: the first checks after it always run.
- A step with `beside` comes right after a step of `checks` with `run`.
- `review` is the last step, and there is one at most.
- Without a step of `work` there is nothing to judge: such a pipeline has neither `checks` nor `review`, and the run
  [ends with the answer](#end-a-run-with-an-answer).

Where steps have a `when`, these rules hold for every way a run can take through the pipeline.

yw knows no other field and refuses a file that holds one.

#### What a run does with it

- **One agent, one session.** The implementer does every step of `answer` and `work` in the same session, unless you
  [ask for a new one or for another agent, or have the run go back](../README.md#follow-stop-and-pick-up-runs). Each
  step of `work` is a commit. It is given the instructions of the step it is in. What you tell the run comes before them
  where the two differ. The answer that ends the last step describes the whole change in the pull request.
- **Work that is sent back** goes to the nearest `work` at the step or before it, and every judge after that work runs
  again. When `red` does not end as it has to, `reproduce` is done again. When the checks or the review refuse the work,
  or the pull request does, it is `fix`. That costs a fix round. Going on to the next step costs none.
- **The commands of a step** run as the required checks do: by `sh` at the top of the tree, in the same environment,
  within `time`, and with outputs that `yw run log` lists. The implementer may run them too.
- **Without a step of `review`** no second agent reads the work before the pull request opens. The pull request says so,
  and so does the note about its merge. No reviewer has to be installed then.
- **Everybody in the project sees** the names of the pipeline and of its steps: the card of the run says
  `reproduce, 1 of 5`. They also read the [answers](#have-the-agent-answer-first) that the run puts on the item. The
  instructions are not sent to the server. The title goes there only from `yw run listen`, and only you see it. A
  command that the implementer runs itself goes there with what it printed, one of the pipeline's included. Only you can
  read it there.

#### Commands that have to fail

`expect = "fail"` shows that a new test really catches the bug. yw sees only that the command failed. It cannot tell a
test that failed because of the bug from one that did not compile. Have your command tell them apart by its exit
status:

| Exit status | What the run does |
|---|---|
| 0 | The new test passed, or it failed in another way than it should: the agent does the step again |
| 75 | Something other than the work is in the way. The run waits and tries again, see [Tell a failure of the machine from a failure of the work](#tell-a-failure-of-the-machine-from-a-failure-of-the-work) |
| 126, 127, or the end by a signal (129 to 192 from a shell) | The command did not come to judge the work. The run is held up at this step and names the command. Put it right, then use `yw run resume <run>` |
| Any other | The test fails as it has to: the run goes on |

A script inside the repository is a file the agent can change. Keep a command that you want to rely on outside the
checkout.

#### Have the agent answer first

A step of `answer` has the agent read the files and say something before it changes any: how it will do the item, or
what it found. Put an `approval` after it, and the run goes on only when you agree.

For a plan that you approve before the work you need no file: choose `plan-first`. Write a file of your own when you
want other instructions or other steps, for example `plan.toml`:

```toml
contract = 1
title = "A plan first"

[[steps]]
name = "plan"
does = "answer"
instructions = "Say how you will do the item: which files change, which do not, and what could go wrong."

[[steps]]
name = "agreed"
does = "approval"

[[steps]]
name = "build"
does = "work"
instructions = "Do the item as the plan says."

[[steps]]
name = "checks"
does = "checks"

[[steps]]
name = "review"
does = "review"
```

The approval is your choice for each pipeline: without that step the agent goes on by its own plan, and nothing waits
for you. Of the pipelines that come with yw, `plan-first` has it.

- **What the agent may do.** Read, and nothing else. It is given no tool that writes, and none of the commands of
  `run.toml`. yw compares the tree afterwards. When the agent changed it all the same, yw undoes the change and the run
  fails with a sentence that names the step.
- **What it can read** outside the tree depends on the program that runs it: with one the files attached to the item
  alone, with another whatever your account can read. See [the rights to read](hosts.md#the-rights-to-read).
  The answer is on the item, for the whole project, before you approve anything.
- **Where you read the answer.** It is a note on the item that begins with `Answer of run r-3f9c0a1b2d4e, step plan:`.
  Where the step has `outcomes`, that line also says which of them the answer comes to, and so does the terminal.
  A note holds 2,000 characters. A longer answer is whole in the file `answer-r-3f9c0a1b2d4e.md` of that note. When the
  server has no room for the file, the note says so in its last line, and the whole answer is in `run.json` of the run on
  your machine. The approval is asked once the note is on the server. Until then the terminal says that it is not, and
  that `yw run resume <run>` puts it there.
- **Who else reads it.** Everybody in the project, as they read the questions of an agent. yw takes the directories of
  your machine out of both. It cannot tell a secret that the agent read and repeated.
- **What only you read.** What the agent says beside its answer, such as a file it could not open. It stands among the
  steps of the run and, when you are asked to approve or the run ends with its answer, in your terminal.
- **Which answers are put there.** The one before an `approval`, and the one a run ends with. What a step answered
  before another `answer` or `work` is not put on the item. When the agent begins a new session, it is told that too.

The run then waits for you, as it does with [a question of its agent](../README.md#when-the-agent-asks): the item is
held for a person, *Questions* and your alerts show it, and no limit of time counts meanwhile.

```sh
yw run answer r-3f9c0a1b2d4e Approve
```

Your consent is the choice alone: `Approve`, or its letter `a`, in upper or lower case. **Anything more is a change you
ask for.** `Approve, but leave the cache out` goes to the agent, which answers anew, and you are asked again. That costs
no fix round, and you can do it as often as the time and the budget of the run allow.

Once you agree, the agent does the work, and is told that you agreed. It works in the same session, unless you asked for
a new one or for another agent meanwhile. The reviewer reads what you approved, whole, as a part of what was asked for.

#### Let the answer choose what follows

An item does not always say what it needs. Have the agent find that out first, and give each case its own steps.
`sorted.toml` mends a bug, and answers a question without a change:

```toml
contract = 2
title = "Mend a bug, answer a question"

[[steps]]
name = "triage"
does = "answer"
instructions = "Find out whether this is a bug or a question. Name the files that show it."
outcomes = ["bug", "question"]

[[steps]]
name = "reply"
does = "answer"
instructions = "Answer the question of the item for the person who asked."
when = { triage = ["question"] }

[[steps]]
name = "fix"
does = "work"
when = { triage = ["bug"] }

[[steps]]
name = "checks"
does = "checks"
when = { triage = ["bug"] }

[[steps]]
name = "review"
does = "review"
when = { triage = ["bug"] }
```

`yw run pipelines` shows what leads to each step:

```text
  sorted: Mend a bug, answer a question
    triage (answer), reply (answer) when triage is question, fix (work) when triage is bug, checks when triage is bug, review when triage is bug
```

To look closer before you trust a pipeline with an item, show it or try it. Both begin no run:

```sh
yw run pipelines show sorted
yw run pipelines try sorted --outcome triage=bug
```

`show` prints each step with what the agent is told and which commands run, and then every way through the pipeline:

```text
Ways of a run
  when triage is bug: triage, fix, checks, review; ends with a pull request
  when triage is question: triage, reply; ends with its answer, and no pull request
```

`try` takes what you suppose of a run and tells which steps it takes, which it leaves out and why. Give `--outcome` for
each step that has outcomes, and `--changed <file>` for each file that the work changes. What depends on something you
did not say is `not known`. With `--json` both give fields.

A run keeps the description it began with, whatever you change in the file while it goes on. yw also keeps each text
that a run on this machine began with or that was [saved in the browser](#change-pipelines-from-the-browser), the last
100 of each file. You can see what you changed and take it back:

```sh
yw run pipelines versions sorted
yw run pipelines diff sorted
yw run pipelines versions sorted 2
```

`versions` lists them with the time from which each is kept, and with a number it prints that text. `diff` shows the
lines that changed since the last version that differs from the file. `diff sorted 2` compares version 2 with the file,
and `diff sorted 2 3` compares two versions. They lie in `.git/yw/pipeline-versions/`, where no branch can carry them.

- **Who decides.** The agent, with one word beside its answer. When the word is missing or is none of the `outcomes`,
  the agent is asked again in the same step, three times in a row at most. When the word is missing after that too, the
  run fails.
- **Several conditions.** A step that names two steps in its `when` is taken when both came to one of the outcomes named
  there. A step that the run passed over came to nothing, and leads to no step.
- **What yw checks before a run begins.** Each way through the pipeline has to follow the rules of the order above, and
  each step has to be on one of them. The refusal names the outcomes that lead to the mistake: `step 'fix': a step of
  checks comes right after each step that does work, when 'triage' comes to 'bug'`. There can be 64 ways at most.
- **An approval cannot be passed by.** A way that does work cannot leave out an approval of another one that does, unless
  it asks you for a different one instead: the agent does not choose whether you are asked. Two ways can each have
  approvals of their own, and then the number of them may differ. Your own `decision` may leave one out: see the next
  section. A way that only answers needs none.
- **The review can be.** You may leave it out for some outcomes. The pull request says then that no second agent read
  the work, and the agent decided on that way. Give every way that works a step of `review` when that is not what you
  want.
- **What a run that may only answer needs.** The run may come to work, so it needs the remote and `gh` from the start,
  as any run that opens a pull request.

#### Decide what follows yourself

A step of `decision` asks you instead of the agent. You read what the agent found, and say which way the run goes.
`decided.toml` mends what the agent found only when you want it now:

```toml
contract = 2
title = "Look first, then you decide"

[[steps]]
name = "look"
does = "answer"
instructions = "Find the cause. Say how large the change would be."

[[steps]]
name = "way"
does = "decision"
question = "Mend it in this run?"
outcomes = ["mend", "leave"]

[[steps]]
name = "fix"
does = "work"
when = { way = ["mend"] }

[[steps]]
name = "checks"
does = "checks"
when = { way = ["mend"] }

[[steps]]
name = "review"
does = "review"
when = { way = ["mend"] }
```

The run waits for you as it does for an approval. Its question is on the item, with the outcomes to choose from and with
the step whose answer you decide upon:

```sh
yw run answer r-3f9c0a1b2d4e mend
```

- **One word decides.** Write the outcome or its letter, and nothing else. Anything more is a change you ask for in the
  answer: the agent answers anew, and you are asked again. That costs no fix round.
- **The agent and the reviewer are told** what you were asked and what you chose.
- **You may decide that no approval is needed.** An `approval` can be on one outcome of your decision and not on
  another. An outcome that the agent names cannot do that.
- **When the run goes back** to an answer before your decision, the decision counts no longer and you are asked again.
- **`yw compare` takes no pipeline with a decision**, as nobody is there to make it.

#### Checks for some files alone

Checks of a page cost time, and a change to the server does not need them. `when_changed` names the files that the
commands of a step are for:

```toml
[[steps]]
name = "pages"
does = "checks"
run = [{ name = "browser tests", command = "/opt/widgets/bin/browser-tests" }]
when_changed = ["web/**", "templates/**/*.html"]
```

- **What counts as changed.** Every file in which the branch of the run differs from its base. A file that is gone or
  has another name counts too. When the run began from the work of others, their files count as well.
- **How a pattern is read.** From the top of the repository. `*` stays in one directory, and `**` goes through any
  number of them: `*.css` is a file at the top, `**/*.css` is one anywhere.
- **When none of the files changed** the run goes on to the next step, and its checks name none of this step.
- **The required checks and the review always run.** They are what a pull request rests on, so they take no
  `when_changed`.

#### Judge the work in two steps at once

A review and slow tests take their time one after the other. With `beside = true` a step begins together with the step
before it:

```toml
[[steps]]
name = "pages"
does = "checks"
run = [{ name = "browser tests", command = "/opt/widgets/bin/browser-tests" }]

[[steps]]
name = "review"
does = "review"
beside = true
```

- **Which steps.** The step before it is one of `checks` with `run`. The step itself is another such step, or the
  review. Several in a row all begin together. Work is never done beside anything: there is one tree.
- **The required checks come first.** Nothing begins before they passed.
- **The run goes on when all of them are done.** When more than one refuses the work, the agent is told of all in one
  fix round. The review is done to its end and paid for, also when the commands beside it fail.
- **When a command could not judge the work**, as when it ends with the exit status 75 each time, the run is held up as
  ever. What the others said of this commit counts after `yw run resume`, the review included.
- **When the machine goes down meanwhile,** a review that was done by then counts too, and is not paid for again. The
  commands that judge the work beside it begin anew with `yw run resume`.
- **Your commands share the tree and the machine.** They may write only what git ignores, and two of them must not
  write the same files or use the same port. Put those one after the other.
- **Time** counts once, as long as the longest of them took. The card of the run names the last of the steps.

#### End a run that one judge keeps refusing

`rounds` in `run.toml` says how often the work of a run goes back in all. `attempts` gives one step a limit of its own.
With `attempts = 2` on the step `review`, the work goes back after the first refusal, and the run ends with the
second:

```toml
[[steps]]
name = "review"
does = "review"
attempts = 2
```

- **It counts over the whole run**, and only what this step refuses. That the step passed the work in between does not
  begin the count anew.
- **The other limits still hold.** A run with no fix round left ends, whatever `attempts` say. So does one that is out
  of time or of its budget.
- **How it ends.** As a run without fix rounds does: its work stays on its branch, and the reason names the step. Where
  a pull request is open already, it waits for you.

#### End a run with an answer

Where no step does `work`, the answer is what the run is for. `research.toml`:

```toml
contract = 1
title = "An answer, and no change"

[[steps]]
name = "research"
does = "answer"
instructions = "Answer the question of the item. Name the files that show it."
```

Add an `approval` after it when you want to send the answer back until it says what you need. The run opens no pull
request and pushes nothing. So you can start it with `yw run` in a checkout that has no remote, and without `gh`. Two
things still count:

- **The base.** `base` is `origin/main` unless you set it. Without that remote, name a branch of the checkout, with
  `yw run <item> --base main` or with `base = "main"` under `[run]`. The refusal that asks for it is
  `base_is_no_branch`.
- **Labels on GitHub.** When `[[run.pipelines]]` chooses by label and the item is a GitHub issue, yw reads its labels
  through `gh`. Name the pipeline yourself then, with `--pipeline`.

The same holds for a run that you ask for on the board, once a pipeline of the machine ends with an answer:

- **Without the remote** `yw run listen` starts, and says `No run that changes the code can start here.` with the
  reason. The board does not know of it. It offers every pipeline, and the machine refuses a run that would open a pull
  request.
- **Without `gh`**, or while it is not signed in, the board offers those pipelines alone. Choose one yourself there. The
  form cannot be sent with *As the machine decides*, because the machine could decide on another.

When every pipeline that your settings lead to only answers, `yw run preflight` and `yw doctor` do not call a missing
`gh` blocked. They say `gh live only (missing_and_only_some_runs_need_it)`.

When it has answered, the run puts the answer on the item, holds the item for a person, gives back the claim it took and
removes its tree. `yw run status` says `answered in a note on its item, without a pull request`. The card stands in
*Needs you* with the run on it until you decide:

- **Nothing is left to do:** *Drop it…* on the card, or `yw drop <item> --reason "<why>"`.
- **The item is to be worked on:** *Lift the hold…* on the card, or `yw lift <item> <hold> --reason "<why>"`. The item
  is ready again, and the next run or person finds the answer among its notes.
- **The answer was the work, and the item counts as done:** `yw claim <item>`, then `yw done <item>`. Its issue closes
  as `[tracker.close]` of the project says.

A claim you held before the run began stays yours, and so does one of a `--related` item. When the machine went down
in between, or the server did not answer, the run is not over yet. `yw run status` says `answered; its item is not
handed over to you yet, resume to finish`, and the board shows it at its work. `yw run resume <run>`, *Have it go on…*
on the board or `yw run stop <run>` does what is missing, and nothing twice.

#### Choose the pipeline of a run

`yw run <item> --pipeline <name>` names it for one run. Without that, `.git/yw/run.toml` decides:

```toml
[run]
pipeline = "careful"               # the pipeline of every run that no label leads elsewhere (default feature)

[[run.pipelines]]
label = "bug"                      # an item with this label, in yw or on its GitHub issue
use = "bug"                        # follows this pipeline

[[run.pipelines]]
label = "docs"
use = "text-only"
```

The first of these that says something counts: `--pipeline` or a choice in the browser, the first row whose label the
item has, `pipeline`, `feature`. Neither case nor the number of spaces between two words tells labels apart, and a
label stands in one row only.

- **Where the labels come from.** An item has the labels its members gave it in yw (`yw edit <item> --label bug`), and
  those of its GitHub issue. yw copies neither to the other place, and a row counts when its label is in either. The
  labels of `--related` items do not count. A label that changes later changes nothing for a run that has begun.
- **When GitHub is asked.** When the run starts, `gh` on your machine reads the labels of the issue in the repository of
  that issue, but only while they can still change the pipeline:

  | The item | The first row that one of its yw labels fits | GitHub |
  |---|---|---|
  | has no GitHub issue | any, or none | is not asked |
  | has a GitHub issue | the first row of the file | is not asked |
  | has a GitHub issue | a later row, or none | is asked, as a row before that one may fit |

- **When GitHub does not say.** The run does not start, and claims nothing: `the labels of gh:acme/widgets#42 can choose
  its pipeline and could not be read`. `yw run <item> --pipeline <name>` starts it without asking.
- **Who decides that way.** Every member of the yw project, as each may label any item. Also everybody who may set
  labels in the repository, and an issue template can set one for a person who may not. That repository is the one of the item's issue. Whoever files the item names the issue, and it can
  lie in any repository. Where the settings of the project list its repositories, a member can name only an issue of
  those; an integration can still name any. None of them can change a pipeline: a label only chooses a row you wrote.
  When a row leads to one without a step of `review`, a label is enough to leave the review out.
- **In the browser**, the form that starts a run asks *Which pipeline* when the machine names more than `feature`. A
  machine with an older yw may name `feature` alone. *As the machine decides* follows the rows above. A pipeline you
  choose there counts as `--pipeline` does, whatever labels the item has. One that cannot be followed is listed too, and
  cannot be chosen.
- **A run keeps its pipeline.** It goes on by the description it began with, also when you change or remove the file or
  the rows. `--pipeline` is not for `yw run resume`.

`yw run listen` names the pipelines of the machine to the board, 20 at most: `feature` and `plan-first`, then those that
`run.toml` leads to, then the others by name. The listener prints which it left out. It reads the files anew every few
seconds, so a new description needs no restart. It works as long as the programs of one of the pipelines it names are
there.

At its start it prints which descriptions that `run.toml` leads to cannot be used, and why. Any other shows on the
board as one that does not fit, and `yw run pipelines` says why. A run that is led to such a one, or to one whose
reviewer the machine does not have, is refused before it claims the item. The board says so, and the terminal of the
listener says why. Another pipeline can still be chosen in the form.

#### Update yw before you add pipelines

A yw that knows no pipelines refuses the whole `run.toml` when it names one, also in the middle of a run. On every
machine that uses the checkout:

1. Let the runs under way end.
2. Update yw with `yw self-update`, and start `yw run listen` again.
3. Add `pipeline` and `[[run.pipelines]]`.

A run with another pipeline than `feature` is written down in a form that such a yw does not read: it leaves the run out
of `yw run status` and does not go on with it. The same holds for a run with a second session, for one whose work
another agent took over, for one that [went back to an earlier turn](#have-a-run-go-back-to-an-earlier-turn), for one
that is yet to do any of these, and for one that began a [review you asked
for](#have-a-reviewer-look-at-an-open-pull-request). A yw that knows no
`outcomes` leaves out every run whose pipeline has them, also one that is over. The run is whole, and goes on once yw is
updated. When a run is
written down in a form that is newer than your yw, `yw run status` says that it `needs a newer yw`. `yw run stop` ends
its process, and every other command leaves it as it is. While such a run names an open pull request that it works in,
no other run goes on in that one. When it names none, a run that is to go on in a pull request begins, and says that
nobody here can tell whether the other one is there too.

### Describe the work in the pull request

`describe = true` under `[run]` names the pull request and the first commit by the line the implementer gives for the
whole change. The item's title stands there when the implementer gives none, or one that would close an issue or name a
path of this machine. It is off by default, because an item can hold what the repository's readers should not see.

The body tells the story of the change first, so that a person understands it without the diff:

- **Why**: why the change is made, in a sentence or two.
- **What changed**: up to five things that a person who uses the project gets.
- **Checked**: the names of the checks that passed, six at most, and how many more there are.

Everything else is folded at the end: the run and the commit it checked, the work items, the related issues, the
choices the implementer made and its full summary. When the implementer told neither a why nor a change, the body
starts with its summary, its choices and the names of the checks, and nothing is folded.

What the implementer says of its turn, such as why it left a finding or what it could not run, goes to the reviewer. You
alone find it among the steps of the run, however the run went on or ended after it. The last of it stays in the run's
journal (`reply` in `run.json`).

yw cuts the paths of the worktree, the checkout, the item's files, the run's records and your home directory out of the
title and the body, changes phrases that would close an issue, and notifies nobody they name.

After a fix round the run rewrites the text only if nobody has edited it. If GitHub refuses that, the run's line says so
and `yw run resume <run>` tries again.

The story also stands in the item's window on the board and at the top of `yw run log <run>`, from the moment the pull
request is open. After a fix round both tell the new story once it is published, also where the text of the pull request
stayed as a person wrote it. With `describe = true` every member of the project reads the story in the window. Without
it the pull request says nothing of it, and only the member who runs the work reads it there.

### Show what a change looks like

Some work is judged by looking at it: a page, a printed document, a chart. `[[run.views]]` in `.git/yw/run.toml` names
commands that take a picture of such a thing. The run takes each picture before the work and after it, and the item's
window on the board shows the two side by side under *How it looks*.

```toml
[[run.views]]
name = "cart"                                    # 1 to 40 lowercase letters, digits and '-', a letter or digit first
command = "/opt/widgets/bin/picture /cart.html"
needed = true                                    # hold the run when there is no picture after the work (default false)
timeout = "2m"                                   # how long the command may take (default 5m)
```

A run takes at most 12 views, each under a name of its own. The settings hold for the whole run, as those of a check do:
change them for the next run, not for one at work.

The machine needs a program that takes the picture. yw brings none.

#### Write the command

`sh` runs the command at the top of the run's tree, with the variables that a check gets and two more. `YW_VIEW_FILE` is
the path to leave the picture at. `YW_VIEW` is `before` or `after`. The command has to:

- **leave one PNG file** at that path and exit with status 0. The sides are 1 to 20,000 pixels and the file holds up to
  5 MiB. A link is refused;
- **fail when it is not the right page.** yw looks whether the file is a PNG, not what it shows. A picture of a sign-in
  page or of an error passes;
- **stop what it started**, such as a server or a browser. yw ends those only when it ends the command itself, because
  the time is up or somebody stopped the run;
- **leave the tree as it was.** Put other files outside it or where git ignores them. A command that changes the tree
  ends the run, as a check that does so ends it;
- **show nothing secret.** The picture goes to the yw server, and with `describe = true` every member of the project
  sees it. Use test data.

This one starts the application of the tree, asks for the page, and takes it with Playwright. `./bin/serve` stands for
the command that starts your application:

```sh
#!/bin/sh
set -eu
port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
./bin/serve --port "$port" &
server=$!
trap 'kill "$server"' EXIT
page="http://127.0.0.1:$port$1"
# The first request waits for the server. The second one fails when the server refuses the page.
curl --silent --output /dev/null --retry 20 --retry-delay 1 --retry-connrefused "$page"
curl --silent --show-error --fail --output /dev/null "$page"
npx playwright screenshot --full-page "$page" "$YW_VIEW_FILE"
```

To try a command, run it at the top of a checkout and look at the file:

```sh
YW_VIEW=before YW_VIEW_FILE=/tmp/cart.png /opt/widgets/bin/picture /cart.html
```

#### What a run does with it

- **Before the work**, once the tree is ready, the run takes every view at the commit the work starts from. A run that
  goes on with an open pull request, or that went back to an earlier turn, keeps the pictures it has.
- **After the work**, once the required checks passed and before the reviewer starts, it takes every view at the commit
  that passed. Work sent back for a fix, or brought up to a new base, is taken anew. After failed checks there are no
  pictures, and a run whose [pipeline](#give-runs-an-order-of-their-own) has no step that works takes none at all.
- **The implementer names** in its closing answer up to 6 views that show its change, each with a caption, or says why
  none does. Only these are shown. The others stay on the machine.
- **The reviewer opens** the named pictures and judges them with the change. An agent that has to fix something can open
  them too. How much else either can read depends on its program: see [The rights to read](hosts.md#the-rights-to-read).

The pull request holds no picture and does not say that there are any.

#### When there is no picture

The run goes on, and the window says why: the command failed, left no file, left something else than a PNG, left too
large a picture, or its time was up. A command is not started when its `timeout` is more than a quarter of the time the
run has left. That does not hold for a picture *after* the work that is `needed`: its command starts while the run has
any time left.

With `needed = true` the run stops instead when the picture *after* the work is missing. `yw run status` shows it as
`held up`, with the view and the file that keeps what the command printed. Settle the cause, then use
`yw run resume <run>`: the run repeats the required checks and takes the pictures it does not have yet of that commit.
When the command exits with 75, the run first tries it again as in
[Tell a failure of the machine from a failure of the work](#tell-a-failure-of-the-machine-from-a-failure-of-the-work).

A missing picture *before* the work never stops a run: what the work adds is not there yet.

#### Where the pictures are kept

- **On the machine**, in `views/` of the run's directory. `yw run log <run>` prints the path of each picture that the
  story shows. `yw run status` and `yw run listen` delete the pictures of a run that is over 30 days after its last
  program ended.
- **On the server**, the pictures that the story shows, in the room of the project's [files](#files). Whoever reads the
  story sees them. They are deleted with the steps of the run (see
  [How long records are kept](#how-long-records-are-kept)).

The machine sends the pictures once the server has the story. When the window says that one has not come from the
machine yet, run `yw run status` there, or have `yw run listen` running. The command sends pictures for a minute at
most, so run it again when some are still missing. The listener tries again after a minute, and as long as none gets
through, after longer and longer pauses of up to an hour. When the window says that the server had no room for one,
remove files or raise `YW_FILES_LIMIT`: the next story of the run brings the picture again.

### Choose how the pull request opens

```toml
[run.pull_request]
draft = true                       # open it as a draft (default false)
template = true                    # true: the repository's template; "own": yours; false: none (default false)
```

- **`draft`** opens the pull request as a draft. You mark it ready on GitHub; yw never does. While it is a draft, a run
  with `[run.ci]` posts no `comment`.
- **`template`** gives the implementer the repository's template for pull requests, and its account of the work follows
  that template's headings instead of *Why* and *What changed*. It needs `describe = true`, since that account is what
  `describe` puts into the pull request. The item's window tells the story all the same.
  The template is read from the commit the work starts from: `pull_request_template.md` in `.github`, else at the top,
  else in `docs`, in capitals or not. A repository without one, or with one longer than 16 KiB, gets the account as
  without `template`.
- **`template = "own"`** gives it your own template instead, for every run of the repository on this machine. Write it to
  `.git/yw/pull_request.md`, 16 KiB at most, or [in the web *Settings*](#change-how-runs-work-from-the-browser). It
  needs `describe = true` too. For example:

  ```markdown
  ## What changed

  ## How it was checked
  ```

  A run reads the file when it starts and keeps that text. Without the file, or with one that is a link, is empty or is
  too long, no run starts: `yw run preflight` says `no_pull_request_template`.

For one run, `yw run 42 --draft` and `yw run 42 --ready` go before `draft` in the settings. In the browser that is *It
opens*, under *More about its pull request*.

### Choose how the branches of runs are named

A run names its branch `<handle>/<item>-work`, by your handle in the project. To have it begin otherwise:

```toml
[run]
branch_prefix = "agents"           # agents/42-work instead of bob/42-work
```

A prefix has 100 bytes at most, may hold a `/` and does not end with one. Git keeps no branch `agents` beside
`agents/42-work`, so the web form refuses a prefix that is the name of a branch you have here or on the remote. Runs that
work already keep the names of their branches.

For one run, `yw run 42 --branch bob/42-rounding` gives the branch exactly this name, and *Branch name* in the browser
does the same. When a branch of this name is there, on this machine or at the remote, the run does not start, and no
number is added to the name. A run that [ends with an answer](#end-a-run-with-an-answer) pushes no branch, so for it
only the branches on this machine count.

### Begin a run from work that is there already

A run begins from its base unless you name other work for it to go on from. In the examples `42` is the item, `12` is
the pull request and `<run>` is the key of a run, as `yw run status` lists it.

| The work is | Command | The work of the run goes |
|---|---|---|
| in your own open pull request | `yw run 42 --pull 12` | to the branch of that pull request, so it appears there |
| in a pull request that somebody else opened | `yw run 42 --pull 12` | to a new branch, and a pull request of its own to the same base |
| the same, and the run may push to their branch | `yw run 42 --pull 12 --push-to-their-branch` | to their branch, so it appears in their pull request |
| in a pull request from a fork | `yw run 42 --pull 12 --run-fork-code` | to a new branch of your repository, and a pull request of its own to the same base |
| in another run of this machine | `yw run 42 --from <run>` | to a new branch, and a pull request of its own: see [From the work of another run](#from-the-work-of-another-run) |
| the same, and that run worked with the code of a fork | `yw run 42 --from <run> --run-fork-code` | as in the row above |
| on a branch that holds the work of such a run | `yw run 42 --base <branch> --run-fork-code` | to a new branch, and a pull request of its own into that branch |

`--pull` takes the number of the pull request or its address. The pull request must be open, in the repository that the
runs of this checkout push to. It is your own when the account that `gh` is signed in to on this machine opened it.

In the browser the form that starts a run has the same under *Start from*, with *An open pull request* and *The work of
another run*. Only a new pull request beside one of your own needs the terminal. The form lists the 50 open pull requests
that changed last, and a search looks through the last 500. *Or type its number* finds every pull request, by its number
or its address.

`--base` does not go with `--pull` or `--from`, since the work has a base already. `--branch`, `--draft` and `--ready`
do not go with a run that works in a pull request which is open already: it makes no branch and opens no pull request.

A run that adds no commit to the work it began from opens no pull request, and says *it added no commit to the work it
began from*.

#### In a pull request of yours

- **What stays.** The commits, the title, the text, the labels and whether it is a draft. When the base got something
  new, it comes in as a merge commit. No commit that was there is rewritten.
- **The item.** Nobody holds it, or you hold it with this pull request [in review](#pull-requests-and-the-integration).
  When nobody holds it, the run claims it and records the pull request.
- **Your claim.** The run takes over the claim you have, and its areas stay. The claim is yours again when the run ends,
  or waits for you, before its first push. When the server does not answer at that moment, `yw run status` or
  `yw run listen` gives the claim back later.
- **The branch on your machine.** When you have the branch, the run brings it forward to the commit of the pull request.
  The branch must hold no commit that the pull request does not show, and be open in no worktree.
- **One run at a time.** Only one run of yours goes on in a pull request, whatever its item is. A start in a terminal
  knows the runs of its own machine alone: when the item is free, it is not refused because of a run on another machine
  of yours. Look at the board first.

With `--beside` the run leaves your pull request as it is, takes its commits to a new branch and opens a pull request of
its own to the same base. The item must be free then.

#### In a pull request that somebody else opened

Without more options the run works beside it, as with `--beside`. The terminal says so. Their commits are part of the
new pull request, and theirs stays as it is.

`--push-to-their-branch` is your consent to push to their branch, for this one run. It keeps their commits. When they
push while it works, the run pushes nothing: see [Go on from commits that others
pushed](#go-on-from-commits-that-others-pushed).

With either, no run begins while another member's claim, for another item, has that pull request in review or works on
its branch. Ask the holder first.

#### In a pull request from a fork

The code of a fork comes from outside your repository, and a run executes it on your machine. Read the change first.
Without `--run-fork-code` yw refuses the start and fetches nothing of the fork. The same option is needed to [begin from
a run that worked with such code](#work-that-has-the-code-of-a-fork-in-it). With it you agree to all of this:

- The commands of `[[run.prepare]]`, `[[run.checks]]` and the other stages, and the agents, run this code with your
  rights. It can do everything that you can do on this machine: read, change and delete your files, send them anywhere,
  and use the programs you are signed in to, such as `git`, `gh` and `yw`. Your home directory with its keys is in its
  reach.
- What it changes outside its worktree stays after the run. That includes the `.git` directory that all worktrees share:
  its hooks, and `.git/yw/run.toml` with the commands of later runs.
- It has the variables that your run settings give: those in `variables`, and those in the `environment` of an agent.
- The agents read the title, the text and the changes of the pull request. yw marks them as data, but they can still
  mislead an agent, and it uses the [tool servers](#what-a-tool-server-can-do) of its profile without asking you.
- Settings for agents that lie among its files can change what the agents do.
- The run pushes the code to a branch of your repository. The CI there runs it with the secrets of the repository.

yw keeps two things away from that code. The files of [`copy`](#give-a-tree-the-files-git-does-not-keep) are not copied
into its worktree, so a command of `[[run.prepare]]` that needs one of them can fail. The other variables of your
terminal are not passed on, a GitHub token for example. The [README](../README.md#what-an-agent-of-a-run-may-do) lists
those that are, and the variables by which an agent's program signs in are among them. Neither is a wall: the run has no
container of its own.

- **How long the consent holds.** For this run alone. With `--pull` it holds for the commit that the pull request shows
  when you start it, and in the browser for the commit you saw: when the fork gets another commit first, the run does
  not start. With `--base` and `--from` no commit is fixed. The run takes what the branch holds when its worktree is
  made, and what the branch got since each time it brings its base in and before each push. With `--from` a run that
  worked with such code, the consent is for the work of that run, and [not for such code that comes into the base
  later](#work-that-has-the-code-of-a-fork-in-it). When the base holds the work of another such run as you start, the
  consent covers that work too. The terminal then names that run, and says whether the consent also covers such code
  that comes into the base later. When the pull request gets another base later, your consent does not go with it. No
  setting in `run.toml` gives this consent.
- **What the run never does.** It does not push to the fork, and the pull request from the fork stays as it is.
- **In a [pool](#repositories-requiring-a-pool).** The code finds what lies in the worktree already: files that git
  ignores and that the pool's `prepare`, an earlier run or you left there, private ones included. yw deletes only what
  stands at the paths of an earlier run's `copy`, and what came into the worktree since that run first copied files
  there. So use a pool for forks only when its worktrees hold nothing private. The files that git ignores and that this
  code left stay there too, until the pool's own `reset` deletes them. Have `reset` do that before you let a pool run
  the code of forks, for example with `git clean -ffdx`. It deletes your own ignored files in the worktree as well, so
  `reset` has to make those anew.

##### Work that has the code of a fork in it

The work of such a run is on a branch of your repository, but the code in it still comes from the fork. A new run gets
that code when it begins:

- from that run, with `--from`;
- from its pull request, or from another pull request that comes from its branch or goes into it, with `--pull`;
- from its branch, with `--base` or as the `base` of your run settings.

yw refuses each of these with `run_from_fork` until you agree again with `--run-fork-code`, and the run then gets no
files of `copy`. Start it in a terminal, with the command that the refusal prints. The browser does not begin such a
run, and does not offer such a branch. The same holds for the work of the runs that begin so.

A run gets no such code later than you agreed to when it began. This holds for a run without your consent, and for one
that you let work with the code of another fork:

- `yw run retarget` refuses a branch that holds it.
- When its base got such code since, the run does not go on. A run whose pull request waits for you stays as it is, and
  `yw run retarget` gives it another base. That command refuses when the pull request may have the code already, as
  another base does not take it out. This is so after somebody merged a branch into it since the run worked there, on
  GitHub or by hand, or put the commits on it with which a run of this machine got the code. `yw run go-on-from` is no
  consent to it either. Go on by hand then, or with the commands that the refusal prints.
- A run that was at work ends before its push and keeps its branch. The refusal prints the command that begins another
  run from there with your consent.
- With `bring_in_base` the run does not have GitHub merge such a base. It leaves the pull request to you, and
  `yw run log <run>` says why.

yw knows this from the runs of this machine alone, by their pull requests and by the names of their branches. It does
not recognise:

- the work of a run on another machine;
- a branch that somebody made from such a branch by hand, or a pull request that goes into one of those;
- such code that came into a base by a merge on GitHub;
- such code in commits that somebody copied onto the work of the run.

Look at where the code comes from before you begin from it. When you know that such code is there and yw does not, add
`--run-fork-code` all the same. The run then gets no files of `copy`, the terminal says that yw knows of no such code
there, and whoever begins from the work of this run is asked again.

#### From the work of another run

`--from <run>` takes a run of yours on this machine:

| That run | The new run begins | Its pull request goes |
|---|---|---|
| has an open pull request | from what this pull request shows. Commits that are only on the machine are not in it | into the branch of this pull request |
| ended without a pull request | from the last commit on its branch, which stays as it is. Edits that were in no commit are not in it | to the base of that run |
| is at work and has no pull request yet | not at all: `run_from_at_work` | |
| ended without a commit that its base does not have | not at all: `run_from_gone` | |
| worked in another clone of the repository and ended without a pull request | not at all: `run_from_elsewhere`. Start in that clone | |

A pull request that goes into the branch of another one shows only its own changes. In a project that protects branches,
a merge there does not complete the item, unless that branch is protected too. In a project that protects none, it does.
So merge the lower pull request first. Once its branch is deleted, GitHub can have the upper one go into the base of the
lower one. The run does not follow by itself: see [Give the pull request another
base](#give-the-pull-request-another-base).

### Bring the base into the pull request

A pull request that waits for you can fall behind its base, or conflict with it. In a checkout of the project on the
run's machine:

```sh
yw run bring-in-base <run>
```

The run fetches the base and merges it into its branch. Git settles what it can. The files that conflict go to the
implementer, which settles them in the same session, unless your words ask for a new one or for another agent. Your
checks and the review then run again on the result, and the merge goes into the same pull request. When the branch holds
the newest base already, nothing changes.

The run goes on only when every conflict is settled. A file with conflict marks is settled when no mark is left in it. Git
puts no marks into a file that one side removed or replaced, such as a picture. The agent has to change such a file, or to
name it in its answer and say what becomes of it. When it does neither, the work goes back to it for a fix round.

- The branch gets a merge commit. It is not rebased, so comments on its lines stay where they are.
- `rounds`, `time`, `budget_usd` and `tokens` cover this work too. When it does not come to an approved result, the pull
  request stays as it was last published.
- It also puts right a pull request whose base was merged on GitHub while commits of the run were still on this machine:
  the two are merged first.
- After it a run can go back to a turn from before it only without the files of that turn: see [Have a run go back to an
  earlier turn](#have-a-run-go-back-to-an-earlier-turn). While a return is not done yet, the command refuses with
  `run_goes_back_first`: use `yw run resume <run>` first.
- It is another thing than `bring_in_base` under `[run.ci]`, which has GitHub merge the base, only when checks named in
  `person` refuse the commit, and never settles a conflict.
- To read beforehand which files conflict, see [See which files conflict](#see-which-files-conflict).

An older yw cannot read the record of a run that is settling such a conflict, or whose agent asked a question that
offers answers. It refuses to go on with a run that was started with `--base` or `--profile`, that [began from a pull
request or from another run](#begin-a-run-from-work-that-is-there-already), or whose pull request [gets another
base](#give-the-pull-request-another-base). It also refuses a `run.toml` that names profiles. Update yw on the machine
instead of going back.

### See which files conflict

```sh
yw run conflicts <run>
```

It names the files in which the pull request of the run conflicts with its base. It takes the commit and the base that
yw saw at the pull request when it looked last, and fetches that base as it is now. When somebody pushed to the pull
request or changed its base since, use `yw run status` first. The command changes no branch and no worktree. Sometimes
git names no file, for example when both sides moved a folder: the command says that too. The run needs an open pull
request, and its machine Git 2.41 or newer.

In the browser *Which files conflict…* at the branch of the run asks the run's machine the same.

Let an agent settle them with `yw run bring-in-base <run>`. To settle them yourself, merge the base into the branch of
the pull request, commit and push. Then have the run [go on from your commits](#go-on-from-commits-that-others-pushed).

### Settle a run and its pull request that went apart

A run and its open pull request can come to differ in three ways. `yw run status` looks at the pull request, names each
difference and prints the command that settles it. In the browser the same stands at the branch of the run.

| What happened | Command | In the browser |
|---|---|---|
| The run left commits on this machine that the pull request does not show | `yw run publish <run>` | *Publish the work it left…* |
| The pull request goes into another base on GitHub | `yw run retarget <run> --base <branch>` | *Go on with that target…* |
| Somebody else, or you by hand, pushed to its branch | `yw run go-on-from <run> <commit>` | *Go on from your commits…* |

Use them in a checkout of the project on the run's machine, while the pull request waits for you. Your checks and the
review judge the result before it is pushed. What this takes counts towards `time`, `budget_usd` and `tokens` of the
run. Words of yours that the run has not heard are no part of this work: they wait until it is done.

A refusal of one of these commands, or of `yw run bring-in-base`, comes at once. What the run still owes the pull
request, such as the wait for its checks, is done by the next `yw run resume <run>`.

When others pushed and the base changed too, agree to the commits first. That command then refuses with
`run_pull_retargeted`, but yw keeps your consent. Name the new base next.

#### Publish the work that a run left

`yw run publish <run>` has the checks and the review judge the commits as they are, and then puts them into the pull
request. No agent changes anything first. When a check or the review refuses them, the pull request stays as it is, and
so do the commits. Then say what is to change with `yw run tell <run> "<words>"` and use `yw run resume <run>`.

When a limit of the run is spent, the command refuses with `run_limit_spent` and names the branch on this machine. You
can push that branch yourself. The other commands of this section refuse in the same way. They name the branch, and the
command by which a run of another item begins from the work.

#### Give the pull request another base

```sh
yw run retarget <run> --base release/2
```

The run merges the new base into its branch. Its agent settles conflicts and whatever the checks or the review refuse.
The run then pushes, and changes the base on GitHub last. In the browser it is *Change its target…*.

- **When the base was changed on GitHub already,** name that branch. The run then keeps to it. Until you do, the run
  does nothing at its pull request and refuses with `run_pull_retargeted`. Or give the pull request its old base on
  GitHub. A run that is [still to go back to an earlier turn](#have-a-run-go-back-to-an-earlier-turn) needs its old
  base.
- **Commits of the old base.** When the pull request would carry commits of the old base into the new one, the command
  refuses with `run_base_floods`, says how many there are and changes nothing. When the base was changed on GitHub
  already, the run only tells you of them.
- **When the work comes to no approved result,** the pull request keeps its base and its commits. The run puts its
  branch back where it was, and names the commit it gave up.
- **When GitHub refuses the change of the base** after the push, the pull request shows the new commits and keeps the
  old base. The terminal says why, and which command is next. Do not merge the pull request so: it holds what the new
  base has too. Change the base on GitHub by hand, then use `yw run retarget <run> --base <branch>` again. When GitHub
  only did not answer, `yw run resume <run>` tries again. The page and `yw run status` do not tell you of a refusal.
- **When somebody gives the pull request a third base** while the run works, the run leaves that base as it is, and the
  terminal says what to do. The branch has the base in it that you named, so do not merge the pull request before you
  settled that.
- **Checks on GitHub that belong to the new base** run with the next commit, not when the base changes.
- **A branch with the code of a fork in it** is refused with `run_from_fork`, unless the run itself began from that
  work: see [Work that has the code of a fork in it](#work-that-has-the-code-of-a-fork-in-it).

#### Go on from commits that others pushed

A run does not work on top of commits it did not make until you agree to them. Until then it refuses with
`run_branch_moved`, which names the commit that the branch shows. Look at that commit, then name it by its full name:

```sh
yw run go-on-from <run> <commit>
```

You agree to this commit and to everything before it that the run did not make. When the branch got another commit
meanwhile, the command refuses with `run_commit_changed`: look again. The checks and the review judge the branch as it
is, and the agent mends what they refuse. Commits that the run left on this machine go along. A merge of the base that
GitHub made in the pull request needs no consent.

### Have a reviewer look at an open pull request

The person of a run can ask for a review while the pull request waits for them. How they ask, who looks and what stays
as it was is told under [Asking for a review](../README.md#follow-stop-and-pick-up-runs). The review runs on the machine
of the run and at the cost of its person:

- **Limits.** Its time, cost and tokens count towards `time`, `budget_usd` and `tokens` of the run. It takes none of
  `rounds`. The `timeout` of the reviewer's profile holds as well. When a limit of the run is spent, `yw run resume`
  refuses with `run_limit_spent` and starts no reviewer. It names the branch, and how a run of another item begins from
  the work.
- **The worktree.** The run checks its branch out again, in a worktree of the [pool](#repositories-requiring-a-pool) or
  in one of its own. That gets the files of `copy`, and the commands of `[[run.prepare]]` run in it. No check runs.
  Afterwards the run lets go of the worktree, as it does after other work.
- **The programs.** The machine needs the program of the reviewer and those of the run's own agents. The reviewer of a
  profile is the one that `run.toml` names when the review begins.
- **A reviewer that changes files.** The run undoes the change, and what the reviewer says does not count.

A review can end without a decision: somebody stopped it, it reached a limit, the reviewer changed the work, its program
ended without an answer, or the worktree could not be made ready, as when a command of `[[run.prepare]]` failed. The
pull request then waits for the person as before, and what the review took counts. `yw run status` says what was in the
way, and the person can ask again. When the command [exits with status
75](#tell-a-failure-of-the-machine-from-a-failure-of-the-work) each time, the run is held up instead, and
`yw run resume <run>` goes on with the review.

### Have a run go back to an earlier turn

How the person of a run asks for it, and what its agent remembers then, is told under [Going back to an earlier
answer](../README.md#follow-stop-and-pick-up-runs). In the worktree and the branch of the run it does this:

1. **It looks for what is in the way** of the files that are to come back, and for a git that holds the index of the
   worktree. When it finds something, it changes nothing, and the words wait: see [When what you ask of a run has to
   wait](#when-what-you-ask-of-a-run-has-to-wait).
2. **It saves the work that is not committed** as a commit of its own, *Work left when the run went back*. It does this
   for a return without files too.
3. **It brings the files back** with one more commit on top of the branch, *Bring back the files of `<commit>`*, when
   the person asked for the files. The branch keeps every commit it had. When the files are the same already, there is
   no such commit. yw does not sign it, also when `commit.gpgSign` is on.
4. **It makes the worktree ready again:** it copies the files of `copy` and runs the commands of `[[run.prepare]]`. Then
   the agent begins.

What git does not hold stays as it is: files that git ignores, a database, a service that runs. When those have to match
the files, let a command of `[[run.prepare]]` put them right.

**The files cannot come back** once work of others came into the branch after that turn, since going back would undo it.
That is the base, by `yw run bring-in-base`, by a rebase before the pull request or by a merge on GitHub. They cannot
come back either once somebody wrote the base anew and it no longer holds the commit that the run works from. The run
can still go back to that turn without the files. When somebody else pushed to the branch, the run does not go back
until you [agree to their commits](#go-on-from-commits-that-others-pushed). When the pull request goes into another base
on GitHub, the run does not go back until you [settle that](#give-the-pull-request-another-base).

**A return comes before everything else at the pull request.** While one that the run took up is not done yet,
`yw run bring-in-base`, `yw run retarget`, `yw run go-on-from` and `yw run publish` refuse with `run_goes_back_first`.
`yw run status` says what to do:

- **Nothing is in the way:** use `yw run resume <run>`, and the run goes back.
- **The pull request goes into another base on GitHub now:** give it its old base there, then use
  `yw run resume <run>`. Until then that command refuses with `run_pull_retargeted`.
- **The base was merged into the pull request on GitHub,** and you asked for the files: they lack what the base
  brought. It is the same when somebody rewrote the base since and the run's commits are no longer on it.
  `yw run resume <run>` refuses with `run_not_gone_back`. Have the run go back without the files:
  `yw run tell <run> "<words>" --back-to <turn>`, then `yw run resume <run>`.
- **The pull request got what the return would leave out:** the run cannot go back any more, and `yw run resume <run>`
  refuses with `run_branches_apart` or `run_from_fork`. Go on in the pull request by hand, or begin a run beside it with
  the commands that the refusal prints. This is so when others pushed to its branch. It is also so when its base was
  merged into it while the run keeps unpublished work here, or while that base holds [the code of a
  fork](#work-that-has-the-code-of-a-fork-in-it) that you did not agree to.

When the base got such code and none of it can be in the pull request, the run goes back and does what you said, but
pushes nothing. Its work waits on this machine until you use `yw run retarget`.

**When the run ends in the middle of it**, as when the machine goes down, use `yw run resume <run>`. The run wrote down
where it goes back to before it changed a file, and does that before anything else. Two things can be left in the
worktree that are yours to remove, since yw does not guess whose they are:

- **`index.lock`**, which a git that was killed leaves in the git directory of the worktree. While it is there the run
  is held up, changes nothing and names the file. Remove it when no git works there, then use `yw run resume <run>`: the
  run brings back the rest.
- **A file that was cut off while it was written.** It is neither as before nor as it is to become, and with it the
  return fails. So look at the worktree before you resume: `yw run tree <run>` prints its path.

When the return fails, a run without a pull request ends as failed, and its worktree stays. Where there is a pull
request, it waits for you as before, and `yw run resume <run>` tries the return again. When the return failed halfway,
that command can refuse with `run_branch_not_brought_back`, because the worktree holds changes or the branch holds
commits that the pull request does not show. Then go on by hand, or release the item and begin a run beside the pull
request: `yw run <item> --pull <number> --beside`.

A return with files fails also when the message of a commit on the branch closes an issue, or names an author in a
trailer such as `Co-authored-by:`. yw makes no commit on top of such a one. Go back without the files there.

When a file came in the way only after the run took the words, the run is held up, and `yw run log <run>` names the
file. Move it away, then use `yw run resume <run>`.

### When what you ask of a run has to wait

Together with your words to a run you can ask for a new session, for another agent, for a return to an earlier turn or
for a review of its pull request, in the terminal and [in the
browser](../README.md#start-stop-and-resume-runs-from-the-browser). Two things can be in the way.

**The machine cannot do it.** The run looks at what you ask before it takes your words. When its machine cannot do that,
your words wait, and a run at work goes on with its own work. `yw run resume` of a run whose pull request waits ends
with the reason, unless something else is left to do. You also read the reason at your words in the window of the run,
and in the terminal once the process of the run ends:

| What the terminal says | What it is | What to do |
|---|---|---|
| *the run settings here name no such profile* | `run.toml` of the checkout the run works for has no profile of this name. | Add the profile there, or ask for another agent. For a return, that is the agent of the turn: choose another turn. |
| *the agent it takes cannot work here now; yw run preflight may say what it lacks* | For example, the program of the agent or of the reviewer is not installed. | Use `yw run preflight` in that checkout and put right what it names. When it names nothing, read the reason under *Which agent goes on* in the window of the run while `yw run listen` runs there. For a review, `yw run resume <run>` ends with the reason. Or ask for another agent or reviewer. |
| *the run has as many sessions as a run can have* | It has 100. | Do not ask for a new one. An agent in the same program goes on in the last session. For a return, choose the last turn of a session: the agent goes on in that one. |
| *its work here and what its pull request shows went apart, and the run has to work on before a review or a return* | For a review or a return. The run left commits on this machine that the pull request does not show, and the base was merged into the pull request on the forge since. `yw run resume` refuses with `run_branches_apart`. | Have the agent work first: say what to do with `yw run tell <run> "<words>" --instead --as-now`, then use `yw run resume <run>`. That brings the two together. Then ask for the review or the return again. When the message says that the run is still to go back, this does not help: go on by hand, or use the commands it names for a new run beside the pull request. |
| *a file that git does not keep lies where one of the files goes that you want back* | For a return with files. The file is untracked or ignored, or `copy` puts one there. It is in the way also when it holds the same. | Move the file away. When `copy` puts it there, go back without the files. |
| *a submodule was at another commit then or holds changes of its own, and git does not take its files back* | For a return with files. It can also be a repository that is new in the worktree. | Go back without the files. |
| *a git works in its worktree, or one that was killed there left its index.lock, and what is in the worktree cannot be saved before it goes back* | For a return, with files or without. A return saves the work that is not committed first, and git makes no commit while that file is there. | When no git works in the worktree, remove the file. |
| *the commit that held the files you want back is gone* | For a return with files. The repository on this machine does not have the commit any more. | Go back without the files. |
| *work of others came into its branch since, or its base was written anew, and taking the files back would undo that* | For a return with files. See [Have a run go back to an earlier turn](#have-a-run-go-back-to-an-earlier-turn). | Go back without the files. |

To go back without the files, say it anew: `yw run tell <run> "<words>" --instead --back-to <turn>`.

**Which file or submodule is in the way, or where the `index.lock` is.** `yw run log <run>` on the run's machine names
it, in the line with `left_waiting`. The server gets only the reason, so the page shows no name. A run that works in a
terminal also prints the name there. Once its pull request waits for you, `yw run resume <run>` ends with it, under the
code `run_not_gone_back`.

Sign in to the program of an agent before you choose the agent. yw does not notice for every program that it is signed
out. Such an agent takes your words and ends without an answer, and a run that has no pull request then fails.

The reason stays at your words while the run does other work. The run looks at the words again before the next piece of
its work, so it takes them by itself once the cause is gone. Once the pull request waits for you, nothing begins by
itself, a review neither: use `yw run resume <run>` then. When the review cannot be done and the run has other work
left, such as words it has not done, that command has it do this work, and the review waits on. To ask for something
else, use `yw run tell <run> "<words>" --instead`, with `--as-now` for the same agent in the same session. Words that
replace a request for a review go to the reviewer too, unless you add `--as-now`, `--back-to` or `--back-before`, or,
without `--review`, `--new-session`, `--profile` or `--usual-agent`. `yw run tell <run> --take-back` takes back what
waits.

When the agent cannot begin after the run took your words, for example because its profile was removed right then, the
run is held up and nobody else does the work. Settle the cause, or say something more and choose another agent. Then use
`yw run resume <run>`.

**A yw is too old for it.** Then `yw run tell` says nothing to the run and names one of these codes:

- `run_sessions_unsupported`: the server cannot pass on what you ask. Upgrade the server.
- `run_words_not_understood`: the run has not told the server that it can do this. A run tells it when its agent begins
  to work. So wait until then, or, when an older yw began the run, update yw on the run's machine and let the process of
  the run end by itself. The run can do it once its agent works again: answer its question, or say what is to be done
  without these options and use `yw run resume <run>`.

Do not stop a run for this: one that has no pull request ends for good. An older yw on the same machine leaves a run
with a second session, another agent, a return or a review you asked for as it is (see [Update yw before you add
pipelines](#update-yw-before-you-add-pipelines)).

### Delete the work of a run

A run that is over leaves its branch, its worktrees and what its programs printed on the machine. Delete them there
with:

```sh
yw run delete <run>
```

In the browser it is *Delete its work…* in the menu of the run.

- **What goes.** Its own worktree, the worktree that was [opened for you](#a-tree-that-was-opened-for-you), then what
  its programs printed, and last its branch on this machine. The commands of `[[run.clean_up]]` run in a worktree before
  it goes. This cannot be undone.
- **What stays.** The run in every list, with its log and its steps, which go [at their own
  date](#how-long-records-are-kept). Everything on GitHub. The branch of a pull request that was open before the run,
  when the run went on in it. The [pictures of its views](#where-the-pictures-are-kept), which go 30 days after its last
  program ended.
- **When it can go.** The run is over. A run that has a pull request is over once this is merged or closed. yw asks
  GitHub each time, since a pull request can be opened again.
- **Changes that are in no commit** keep everything: nothing is deleted while a worktree holds some. Files that git
  ignores do not count and go with the worktree.
- **Commits that are nowhere else.** When no other branch or tag has them, here or at a remote as far as the checkout
  knows, the command deletes nothing, lists them, and prints the command by which you agree to lose them:
  `yw run delete <run> --with-commits <commit>`. That agreement holds as long as the branch ends at this commit.
- **A deletion that was cut off** goes on with what is left when you ask for it again.
- **A later run can get the name** of a branch that is gone, whether yw deleted it or you did by hand. To delete the
  work of the first run then leaves the branch of the later one alone. The first run's work is gone: no run begins from
  it, and no worktree is opened for it.

### When a start or a change is refused

The codes below are those of the sections above. A refusal prints its code, and a sentence with the names, branches and
commits it is about. Unless a row, or what stands below the table, says otherwise, nothing was changed.

**A run does not begin:**

| Code | What it is | What to do |
|---|---|---|
| `run_start_misfit` | Two of the options do not go together, such as `--draft` or `--branch` in a pull request that is open already. | Leave out the one that the sentence names. |
| `pull_unnamed`, `pull_elsewhere`, `pull_unknown` | What you named is no number and no address, belongs to another repository, or is not found. | Look at the number. `gh auth status` says which account reads it: that account may not see the pull request. |
| `pull_unread` | GitHub did not answer. | Try again. |
| `run_pull_refused` | No run can begin from this pull request: it is merged or closed, its branch is the default one, a protected one or its own base, or git does not take the name of its branch. Or it is from a fork, and you did not agree to run that code, or asked to push to it. | Do what the sentence says. For a fork, read [what you agree to](#in-a-pull-request-from-a-fork). |
| `run_pull_of_another` | Somebody else opened the pull request, and the run was to push to it. | Have the run work beside it, or agree with `--push-to-their-branch`. |
| `run_pull_moved` | The pull request got another commit since you looked at it, or while the run began. | Look at it and start again. |
| `run_pull_held` | Another member's claim, for another item, has this pull request in review or works on its branch. | Ask the holder. `--beside` does not help here. |
| `run_item_held` | Somebody else holds the item. Or a run of yours has it. Or you hold it yourself, without this pull request in review or for work beside it. | When somebody else holds it, ask them. When a run of yours has it, have that run go on. When you hold it yourself, record the pull request with `yw claim review <item> --pr <owner>/<repo>#<number>`, or release the item. |
| `run_waits_there`, `run_at_work` | Another run of yours waits with this pull request or works in it, or works on this item. | Have that run go on. When it spent a limit it cannot: go on by hand on its branch, or begin a run of another item from it. The sentence names the branch and the command. `yw run stop` does not end a run whose pull request is open: it ends when that is merged or closed. |
| `run_branch_taken` | Git cannot make the branch: one of this name is there, here or, for a run that pushes, at the remote. Or one stands in its way, as `bob` does for `bob/42-work`. | Choose another name with `--branch`, or rename the other branch. |
| `run_branch_open_elsewhere` | The branch of the pull request is open in another worktree or in your checkout. | Switch to another branch there and start again. |
| `run_branch_has_own_commits` | The branch on this machine has commits that the pull request does not show. | Push them or take them off the branch, then start again. |
| `base_is_no_branch`, `base_of_another_remote` | The base is no branch, or not one of the remote that `base` in `run.toml` names. `HEAD`, `origin/HEAD`, a tag and a commit are none. A tag that has the name of a branch hides that branch. | Choose another base with `--base`, or put `base` right. |
| `run_from_at_work` | The run you named has not ended and shows no pull request yet. | Wait for its pull request, or stop it. |
| `run_from_gone` | Its branch or its checkout is not there any more, its work was deleted, it ended before it had a branch, or the branch holds no commit that its base does not have. | Start from the base. |
| `run_from_elsewhere` | Its work goes to another repository than the one of this checkout, or is only in another clone of it. | Start in the checkout of that repository, or in the clone that the sentence names. |
| `run_from_fork` | The run you named worked with the code of a fork, or the pull request or the base has the work of such a run in it. The base can have got it after your run began. Your consent was for that run alone. | Read [what you agree to](#in-a-pull-request-from-a-fork), then use the command that the sentence prints, or choose another base. |
| `run_copies_left` | Files that another run copied into the worktree of the pool could not be deleted. | Delete them there, then start again. |
| `run_from_over` | Its pull request is merged or closed, or its branch is not in this repository. | Start from the base. |
| `server_too_old` | The server cannot pass your claim to a run. | Upgrade the server, or release the item and start again. |

With `run_branch_taken`, `run_branch_open_elsewhere`, `run_branch_has_own_commits`, `run_copies_left` and
`server_too_old`, and with `run_pull_moved` while the run begins, the run is written down already. It ends as failed,
and you can start another.

**A run does not go on in its pull request:**

| Code | What it is | What to do |
|---|---|---|
| `run_branch_moved` | Somebody else pushed to the branch. | Look at the commit it names, then [go on from it](#go-on-from-commits-that-others-pushed). |
| `run_commit_changed` | The branch is not at the commit you agreed to. | Look at the commit it names, then use the command it prints. |
| `run_branch_not_moved` | Nobody else pushed. | Use `yw run resume <run>`, or the command you need. |
| `run_pull_retargeted` | The pull request goes into another base on GitHub than the run keeps to. | [Name that base](#give-the-pull-request-another-base), or give the pull request its old base on GitHub. A run that is still to go back to an earlier turn needs the old base. |
| `run_base_unfit`, `run_base_unchanged` | The base you named cannot be one, or is the one it has. | Name another branch of the same remote. |
| `run_base_floods` | The pull request would bring commits of its old base into the new one. | Choose a base that has them. Or close the pull request, use `yw run status`, release the item with `yw release <item>`, and start a new run from the new base. |
| `run_nothing_to_publish` | The run left no work, or is not done with what it left. | In the second case use `yw run resume <run>`. |
| `run_limit_spent` | The time, the cost or the tokens of the run are used up. A new value in `run.toml` changes nothing for it. | The run does no more work for you. Finish by hand on its branch, or give what is left to another item: `yw run <item> --from <run>`. Push the branch that `yw run publish` names yourself when it holds work that the pull request lacks. |
| `run_claim_changed` | The claim that the run works under is not there any more, or is another one: somebody released it, took it over or claimed the item anew. Or your claim on a `--related` item is gone or went stale. | The sentence names the item, says what became of the claim, and gives the commands that help. See also [A run that lost its claim](#a-run-that-lost-its-claim). |
| `run_at_work` | A process works on the run. | Wait until its pull request waits for you. Or stop the run when its pull request is open: without one, a stop ends it for good. |
| `run_has_its_branch` | Nothing works on the run, and its pull request does not wait for you: the run was interrupted, is held up, asks you something, or is over. | Use `yw run resume <run>`, or answer its question. When it ended without a pull request, [begin another run from its work](#from-the-work-of-another-run). When its pull request was merged or closed, start from the base. |
| `run_branches_apart` | The run is still to go back to an earlier turn, or to have a review, and its work here and its pull request went apart. | The sentence says what to do: tell the run something to work on first, or go on in the pull request by hand. |
| `run_goes_back_first` | A return to an earlier turn is not done yet. | Use `yw run resume <run>` first. |
| `run_branch_not_brought_back` | The branch could not be checked out again. | The sentence says why. See [Recover a run](#recover-a-run). |
| `run_copies_left` | Files that another run copied into the worktree of the pool could not be deleted. | Delete them there, then use `yw run resume <run>`. |

**The files that conflict are not told, or the work of a run is not deleted:**

| Code | What it is | What to do |
|---|---|---|
| `run_without_pull`, `run_over` | The run has no pull request yet, or is over, so nothing conflicts. | Nothing. |
| `run_without_base` | An older yw began the run and did not write down its base. | Merge the base by hand to see the files. |
| `git_too_old` | The Git of the machine is older than 2.41. | Update Git there. |
| `run_conflicts_unknown` | Git or the remote did not answer. | Do what the sentence says, then try again. |
| `run_not_over` | The run is not over: its pull request is not merged or closed, or it has none and did not end. Or its item is still to be handed over. | Use the commands that the sentence names: they depend on where the run stands. A run whose pull request waits for you ends when that is merged or closed and you use `yw run status`. One without a pull request ends with `yw run stop <run>`. |
| `run_pull_open`, `run_pull_unread` | The pull request is open, or GitHub did not say whether it is. | Merge or close it, or try again. |
| `run_holds_worktree` | The run has not given its worktree back to the pool. | Use `yw run resume <run>`. |
| `run_tree_changed` | A worktree holds changes that are nowhere else. | Commit them to a branch or undo them. |
| `run_tree_locked` | Git keeps the worktree locked. | Use `git worktree unlock <path>`. |
| `run_tree_kept` | Git could not remove the worktree, or look into it. | Do what the sentence says, then ask again. |
| `run_tree_busy` | Another process opens or removes the worktree that was opened for you. | Try again in a moment. |
| `run_tree_unknown` | What lies in the place of the opened worktree is not known as one of the run. | Move it away. |
| `run_branch_open` | The branch is open in a worktree of yours. | Switch to another branch there. |
| `run_commits_only_here` | Commits of the branch are nowhere else. That is usual after a squash merge, once the branch is deleted on GitHub and your checkout has dropped it (`git fetch --prune`). | Push them or give them a branch, or use the command it prints to lose them. |
| `run_being_deleted`, `run_at_work` | Another process deletes the work, or works on the run. | Wait until it is done. |
| `run_branch_unread`, `run_outputs_unread` | The branch, or what the programs printed, could not be looked at. | Do what the sentence says, then ask again. |
| `run_files_left`, `run_outputs_kept`, `run_branch_kept` | Some of the work could not be deleted. | Settle the cause it names, then ask again. |

A deletion looks at everything first, and refuses before anything goes. When something stops it later, the branch is
still there. Worktrees can be gone already. What the programs printed is there as long as a worktree is.

#### A run that lost its claim

A run works under the claim that it made or took over. When that claim is gone, a later claim of the same item does not
take its place, also when it is yours. The commits stay on the branch of the run. Once nobody holds the item, start
another run from them:

- **With an open pull request:** `yw run <item> --pull <number> --beside` takes its commits to a new pull request. Then
  close the old one. A run that goes on in the old one is refused with `run_waits_there`, since the first run still
  waits there.
- **Without a pull request:** end the run with `yw run stop <run>`, then use `yw run <item> --from <run>`.

The run can still go on in these cases:

- **Your claim on a `--related` item went stale.** Claim that item again, then repeat the command. When the run waits
  for the answer to a question, the command is `yw run watch <run>`.
- **Only the pull request was taken off your claim,** after the run gave that claim back before its first push, and you
  still hold the item. Record the pull request again and use `yw run resume <run>`.

### Recover a run

A run records its GitHub repository and its base when it is created, and keeps them: another `base` in `run.toml`
changes nothing for it. The remote of that base must still lead to the same repository. If you renamed the remote or
gave it another address, take that back before resuming. Equivalent GitHub URLs with and without the `.git` suffix
refer to the same repository. An older journal can recover the destination from a saved publication
attempt. If an unfinished run has neither record, inspect its worktree. Save any edits in a
still-preparing worktree yourself before stopping. The run can create a rescue commit only after
the journal records the assignment. Use `yw run stop <run>`, then check `yw item <key>`.
Stopping releases only a claim the run can prove it acquired. A renewed claim or one without
ownership evidence can remain. Check who holds it before starting a new run.

When a command refused with a code, look for it first under [When a start or a change is
refused](#when-a-start-or-a-change-is-refused).

1. Read `yw run log <run>`, and with `--output <number>` what a program of the run printed. Inspect the saved branch or
   retained tree before changing it. Keep the journal private. It can contain the item text, tool output and answers.
   For a stopped run, check the activity lines or the `events` array from `yw run log <run> --json`. `stop_signal`
   records the last observed SIGTERM, SIGINT or SIGHUP. An explicit `yw run stop` also records a request to stop the
   driver. `lease_unheard` means the server did not answer when the driver confirmed its worktree, and `lease_heard`
   that it answered again. The run works on meanwhile. After 30 minutes without an answer, not counting the time the
   machine slept, it stops with `stop_lease heartbeat_network` or `stop_lease heartbeat_timeout`. `stop_lease
   remote_hold_missing` means the server returned no matching hold. Check the current holder before starting again.
   `stop_project` means that the run's project takes no changes any more, and the words after it say why: it is to be
   deleted, or it moved to another server. The run says at the terminal on which branch and in which tree its work is.
   If the project is kept, `yw run resume <run>` goes on with it.
   `report_unsupported` means that the server takes no word of where the run stands from this machine, and the code
   after it says why: `server_too_old` (upgrade the server), `client_too_old` (upgrade `yw`), `unauthorized` (sign in
   again with `yw login`) or `unexpected` (something other than yw answered, for example a proxy). `report_refused`
   means that the server refused one report, with its code. `steps_unsupported` and `steps_refused` say the same of what
   its agents did, and `steps_unreadable` that the file `steps.jsonl` beside the run's journal could not be read.
   `changes_unsupported` and `changes_refused` say the same of the files it changed: under *Changes* the Kanban screen
   shows what was told before that, or nothing. `changes_unreadable` means that git could not read them, with its
   reason. It is tried again while the run works. After that `yw run status` or the listener tries it, twice at most.
   `pictures_unsupported` says of the [pictures](#show-what-a-change-looks-like) what `report_unsupported` says of a
   report. `picture_refused` means that the server refused one of them, with its code, and `picture_gone` that its file is
   not in the run's directory any more. Neither of these two is sent again for the same story. A picture refused with
   `files_full` is asked for again with the next story of the run.
   The run works on, and the Kanban screen shows less of it. Older journals may contain only `stopped`, which does not
   identify the cause. An agent that ends before its answer is started again, in its session if it has one, three times
   in a row at most. Then the run fails with *the agent did not return a usable response*.
2. For an interrupted run, take back every change of a setting that is not among those
   [you can change while runs work](#follow-the-checks-on-the-pull-request): for example of the checks, the commands or
   the variables. Turn `describe` on again if you turned it off. Put back each variable that `environment` gave an agent
   of the run: its value can be [another one](#a-run-that-already-began), which holds from then on. The programs of its
   agents must still be installed. You need both also when you have another agent go on. Use `yw run resume <run>` from
   that checkout. Saved limits remain in force. A changed commit requires new checks and review.
   If a capped turn lost its usage, further agent work stops. Inspect what survived before starting over.
3. If publication is pending, check the exact repository, base, head branch and SHA. A recorded create
   request may already have reached GitHub. When the result is uncertain, resume checks for the PR
   without resending the request. If GitHub explicitly refused creation, correct the reported problem
   and resume to retry. A push that would replace an unexpected remote commit is refused.
4. If only a claim handoff or a PR label is pending, restore the missing permission or label and resume.
   Completed handoffs are retained. The agents do not run again for these retries. A pending label
   does not prevent `yw run status` from settling a recorded pull request.
5. To stop active work, use `yw run stop <run>`. For a waiting question use `yw run answer <run> -`
   and supply the answer on standard input, or stop to release the hold.

### Optional labels

Labels are off by default. Create the required labels separately before enabling them. To add an existing
label only after a confirmed creation response, set `pr = "factory:pr"` in `[run.labels]`. A pull request
found during recovery cannot establish who opened it. The client adds the label through REST and keeps
other labels intact. Labels carry no permission to merge, release or close an issue.

For issue labels, enable the tracker and install a trusted verifier outside the checkout. Use its
canonical absolute path and replace the example digest with the first field of
`shasum -a 256 /opt/widgets/bin/verify-release`. Keep the verifier and its inputs under operator
control. Leave delivery disabled if you cannot establish which commits a release includes.

```toml
[run.labels]
pr = "factory:pr"
delivered = "factory:delivered"

[run.labels.delivered_verifier]
program = "/opt/widgets/bin/verify-release"
sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
timeout = "10s"
```

After a release, run `yw run reconcile <run>`. The labels stay pending while the run itself published nothing in its
pull request. For each issue the verifier reads one JSON object
on standard input with `item`, `repo`, `number`, `pr`, `checked_sha`, `run` and `event`. Check those facts
against the release record. A release can include a PR that the forge never marked merged. A merged
or closed PR alone proves no release. Exit nonzero when proof is missing. On success return a JSON
object of at most 8192 bytes with the original object in `facts`, a stable event identifier in
`event_ref` and `"proof": "release_inclusion"`. The tracker queues the addition and deduplicates
repeat submissions. Check `yw tracker status` for pending writes. A permission refusal on one
repository blocks its action. Restore access before retrying. An administrator cannot take over a
departed member's issue label attestation. A newly authorized filing needs its own proof.

Only sites with an independent record of closure by the factory should set `closed = "factory:closed"`
and supply a separate `[run.labels.closed_verifier]` with the same fields. It must attest
`factory_closure`. Human and QA closures do not qualify. Reconciliation never closes an issue.

The issue label queue needs the server migration that adds `add_issue_label` to `tracker_actions`.
Take a [snapshot](#snapshots) before upgrading. Verify pending actions and the next action number on a
restored copy. To roll back, stop the upgraded server, preserve its database and restore the pre-upgrade
snapshot with the matching server version. Account for writes since the snapshot before resuming the worker.

### Repositories requiring a pool

Set `worktree = "pool"` under `[run]` to require a pool even before one has been configured.
A checkout with a configured pool always uses it. The pool is declared in `.git/yw/worktrees.toml`,
by hand or [from the browser](#change-the-worktree-pool-from-the-browser).
Run `yw worktree list` to check preparation.
Preflight only reads local state. At launch yw checks server support for run claims and takes
a prepared worktree under a session named for the run. If no prepared tree is available,
the run cannot start work. No standalone tree is created.

Run the agents with the same version of `yw` for their hooks as the driver uses. The launcher
sets `YW_RUN` for each agent. When a hook or sync sees it, yw checks the active driver, its saved
session and the exact worktree before using the holder's session for edits and heartbeats.
Guest session and worktree events leave the holder in place. The driver releases the hold.

The driver renews its hold while working. A question leaves the tree reserved. Answer or
resume from the same machine and account. If ownership cannot be confirmed, inspect the
hold and recover any work before reusing the tree. After handoff or a successful stop,
yw releases the hold and leaves the directory in the pool. The next borrower resets it.

Before enabling pooled runs, test two concurrent runs by one member in different trees. Verify that
each agent can use only its own tree. Exhaust the pool and check that no standalone tree appears.
Interrupt preparation, lose a heartbeat, time out a check, stop and resume the driver. In each case
verify that unsaved work survives before reset, preparation can repeat, and a released tree can be
taken again. Never remove a pool tree through Git. How to remove the trees that a changed pool left behind is told
[with that change](#change-the-worktree-pool-from-the-browser).

## Worktrees

A member's machine may lend the worktrees of a pool beside a checkout to the member's sessions and their agents; the
machine prepares and resets them, and the server keeps only who holds which. A hold row names the member, the machine
and pool its client named (an id and a digest the server shows to the member alone), the worktree, the holder's session
and agent, the host, the purpose, the item, and when it was taken and last seen. Nothing about a free worktree is kept,
and a pool with no hold leaves no row.

A hold ends when it is released, when its session ends (`POST /v1/sessions/{id}/end`), when its member is removed, or
when its holder goes unseen for 20 minutes (an agent) or 12 hours (a session). The same 30-second sweep that applies the
slots ends the silent holds of every pool with a hold, each pool in a transaction of its own; a pool that fails to sweep
is logged (*a worktree pool could not be swept*) and the others are swept. The worktree events reach every member of
the project, as the rail's *Worktrees held* lists every member's holds; they carry the host, the worktree, the
holder's kind and purpose, and never the machine, the pool, the session or the agent. An admin ends a hold
with `POST /v1/admin/worktrees/force-release`, naming the member, the host and the worktree as `GET /v1/worktrees`
lists them under `board`; the member is sent the reason.

## Pull requests and the integration

A team that works on branches and pull requests declares, per repository, the branches and tags only some members may
push to and whether its pull requests get a status (`docs/api.md` lists the fields). For a project with several repositories
each entry of `repos` carries its own; a project with one writes them at the top level:

```toml
[[protected_refs]]
ref = "refs/heads/main"
pushers = ["alice"]

[[protected_refs]]
ref = "refs/heads/release/*"  # release branches: a prefix and one '*' at the end
pushers = ["alice"]

[[protected_refs]]
ref = "refs/tags/v*"          # release tags: a literal prefix, optionally ending in one '*'
pushers = ["alice"]

[pr_status]
enabled = true
context = "dibs"
describe_holder = false
```

- **Protected branches** are what keeps the agents to the rule where the forge's plan has no branch protection or
  required reviews: a push there by anyone not in `pushers` is refused by the agent's command check and by
  `yw check --push`, and so is a push whose branches cannot be read. Each push is judged against the repository of
  the remote it goes to; a fork protects nothing. Install the pre-push hook so that it passes git's arguments on:
  `exec yw check --push --remote "$1" --url "$2"`. It judges protected branches from what the machine remembers, so
  a push to one is refused while the server cannot be reached. Nothing on the server can stop a person who pushes with
  `git push --no-verify`, or a merge through the forge's web pages; the rule is the team's agreement.
- **Branch patterns** (`refs/heads/<prefix>*`) protect every branch whose name starts with the prefix, such as the
  release branches of a team that cuts release branches named `release/<version>` and lets only the members who cut
  releases push to them, while everyone else's work reaches `main` through pull requests. A pattern is judged as a
  branch named exactly, failing closed the same way, and a refusal names the branch pushed and the pattern. The prefix
  is not empty (`refs/heads/*` would cover every branch) and the `*` comes once, at the end. A merge into a branch a
  pattern covers delivers the work as a merge into a protected `main` does. A slot's `freezes` takes a pattern too
  (`api:refs/heads/release/*`): while it is held, nobody else pushes to any release branch, and the pull-request status
  of every pull request into one is `failure`.
- **Protect `main` too.** A merge delivers its work, and completes the claim that recorded it, only into a protected
  branch; a repository that protects no branch at all counts a merge into any. So a repository that protects
  `refs/heads/release/*` and not `refs/heads/main` counts no merge into `main`: protect `main` beside the pattern for
  merges into it to complete claims. Applying such settings answers with a warning that names the repository.
- **Protected tags** (`refs/tags/<name>`, or `refs/tags/<prefix>*` for every tag that starts with the prefix) keep
  release tags to the members who cut releases. The agent's command check and the pre-push hook both judge them, and
  both fail closed: a push that names a covered tag (`refs/tags/v1.0`, or a short name such as `v1.0`, which git may
  resolve to that tag), deletes one (`:refs/tags/v1.0`, `--delete`), or may push any tag (`--tags`, `--follow-tags`,
  `push.followTags`, `--mirror`, a `remote.<name>.push` setting) is refused for anyone not in `pushers`. A tag's
  refusal names no way past it. A slot's `freezes` takes branches only.
- **Do not rely on a tag rule until every member runs yw 0.1.1 or newer.** A client older than 0.1.1 cannot read a
  tag rule, so the server leaves tag rules out of the settings it serves such a client (it knows the version from the
  `User-Agent`): that client still judges the protected branches, and lets every tag push through, from its agents'
  command check and from its pre-push hook alike. Once 0.1.1 has been out long enough, raise `YW_MIN_CLIENT` to it
  ([client versions](#client-versions)); an older client is then refused and says so, rather than letting tags through
  without a word.
- **Do not rely on a branch pattern until every member runs yw 0.1.2 or newer.** A client older than 0.1.2 cannot
  read one, so the server leaves the branch patterns out of what it serves such a client — the protected refs and the
  frozen refs that are patterns, in the settings and in the slots' answers — and keeps the branches named exactly: that
  client lets a push to a branch only a pattern protects or freezes through, from its agents' command check and its
  pre-push hook alike. A machine that upgrades fetches the settings again rather than judging from what its older
  release remembered. Once 0.1.2 has been out long enough, raise `YW_MIN_CLIENT` to it.
- **A claim lives through review.** A member records their pull request on each of their claims it delivers (`yw claim
  review <item> --pr <owner>/<repo>#<number>`, once for each item); the claim never goes stale and is never released
  while in review, and it keeps its areas unless its item's tracker moves into a state the project lists in
  `free_areas_at` (it then gives up every area) or the sweep gives back an area that saw no edit of its work for
  `idle_area_after`; declaring the area again takes it back while it is free. Its review ends when the integration
  reports the merge or the close of a pull request it recorded, or when its holder removes one recorded by mistake
  (`--drop-pr`); and the claim itself still ends as any claim does — its holder releases or completes it, an admin
  forces its release, or the member is removed. Only a merge into a protected branch (any branch, in a repository that
  protects none) completes it. One merge completes every claim that records the pull request, unless the claim waits for
  another: one it records too, one its holder said follows (`--more`), one that brings in the work of a pull request that
  left it undelivered, or one yw expects from another repository the claim has a branch in (for both, see
  [The forge](#the-forge)).
- **Who records a pull request.** The holder does, with `yw claim review` or in the window of the item. A run records
  its own. Where the project's `tracker` table has yw read GitHub, yw also records an open pull request by itself: on
  the claims of its author that work on its branch, or on the one claim of its author whose item the branch or the title
  names by number. [`proposals`](#the-forge) says which numbers count.
- **Taking one off.** When a pull request stands at the wrong item, its holder removes it:
  `yw claim review <item> --drop-pr <owner>/<repo>#<number>`, or *Take back…* beside it in the window of the item. yw
  does not record it there again while it stays open.
- **An integration closes the loop.** yw speaks no forge API. A worker holding an `importer` token
  (`yw admin member add worker --name "Integration" --role importer`) watches the forge and calls
  `GET /v1/review-claims`, `POST /v1/prs/merged`, `POST /v1/prs/closed` and `GET /v1/pr-status` (and reports a pull
  request the forge says does not merge cleanly on `POST /v1/prs/state`, for the [pilot figures](#a-pilots-figures) and
  so that yw tells the holder of each claim that records it),
  then writes the status
  on each open pull request's head commit — only when its state or description changed since it last wrote one for that
  commit, since a forge keeps a bounded number of statuses per commit and counts each write against its limits. On
  **every pass** it reconciles every pull request `GET /v1/review-claims` lists — asking the forge where each stands and
  reporting those already merged or closed — not only the pull requests that changed recently: a pull request merged
  before its holder recorded it, or while the worker was down, is reported that way and no other. Every report is
  idempotent: a repeat answers `matched: false`.
- **A silent integration is shown** where the project relies on one: while a claim is in review or a repository's
  `pr_status` is enabled. yw records an `importer`'s calls, at most one a minute; when none has called for 15
  minutes, `GET /v1/status`, the session brief, `yw status` and the *Integration* card of Now say since when. Merges
  then complete no claims and statuses go stale until it calls again: check the worker. A project that relies on no
  integration shows nothing.
- **`describe_holder`** decides whether a status names the slot, its holder and their purpose. Everyone who can read the
  repository reads a status; keep it `false` where they should not see who holds what.

## Branches and overlaps

yw tells two members when their branches meet, before the second merge does: both change one file, one changes a
published contract the other's work depends on, or a merge into the base changed files a branch still changes on an old
base. Every claim records the branch its holder's checkout is on (the hook and the heartbeat send it); the rest comes
from the integration and the settings.

- **Declare what is published.** Per repository (at the top level for a project with one), `contracts` lists the paths
  other work depends on and who consumes them, and `area_deps` which areas depend on which:

  ```toml
  [[contracts]]
  paths = ["packages/*/src/Api/**"]

  [[contracts]]
  paths = ["schema/**"]
  consumers = ["web:*"]

  [area_deps]
  search = ["billing"]
  ```

  `area_deps` may be generated from the packages' own manifests. A change takes effect at once: the stored footprints
  are read again under the new settings, and the contract overlaps that makes are announced.
- **Report the footprints.** On every pass the integration reads the branches of the live claims with one call,
  `GET /v1/claims`, asks the forge what each branch changes against its base, and sends it with
  `PUT /v1/items/{id}/footprint`. For GitHub, that is `compare/{base}...{branch}` (conditional on its ETag), and the
  report's fields come from its answer: `paths` from `files[].filename` (at most 3000, `truncated: true` when the forge
  capped the list), `base` the base branch compared against, `base_sha` from `merge_base_commit.sha` and `base_at` from
  `merge_base_commit.commit.committer.date` — the merge base and its time, never the base's tip: that is what tells a
  branch that has a merge from one that does not. A repeat changes nothing, and a branch the claim no longer records
  answers `stored: false`. A branch deleted after its merge sends nothing; a footprint goes when its claim ends, its
  branch changes, or its branch is the one a delivering merge brought in. Send the merged pull request's `files` and
  its `head` branch with `POST /v1/prs/merged`, too: without `files` the merged branch's footprints stand for what
  moved, and without `head` every claim that recorded the pull request is taken to have been on the merged branch.
- **What it costs.** A footprint's paths are kept one row each, under an index by path, so the claims sharing a path
  are found by looking up the reported paths, not by reading every footprint; the contract overlaps are derived from a
  small summary of each footprint (its areas and its contract paths). A settings change reads every footprint once.
- **What people see.** Each overlap is announced once in a message from yw to the holders it concerns (`high` for a
  shared file or a contract, saying which claim lands first; `normal` for a moved base, which every merge brings, to be
  rebased onto when the claim is next worked on), and listed by `GET /v1/status`,
  `yw status`, the Overlap card of Now and the claim's inspector in Claims while its claims are live. A claim going
  stale ends no overlap and is not told again when it comes back; an overlap ends when a footprint, a branch or the
  settings it rests on change, when a merge brings its branch in, or when a claim it names ends. Removing a repository
  from the settings drops its footprints and what they made.
- **Branches the client cannot read.** The hook and the heartbeat read the branch from git's files without starting git:
  `HEAD` of the directory `GIT_DIR` names, or of the nearest `.git` (a linked worktree's `.git` file is followed). A
  repository that keeps its refs in a reftable has a `HEAD` that names no branch (`refs/heads/.invalid`), so its claims
  record no branch and get no footprint.

## Feature work over debt work

A claim is of a kind, `feature` (the default) or `debt` (`yw claim <item> --debt`, MCP `yw_claim` with
`debt: true`), so that feature work does not wait days behind a clean-up. A feature claim that declares an area other
members hold only under debt claims waits for it instead of being refused, and yw asks the debt holder, in an
`urgent` message that asks to be acknowledged, to tell their person and, once they agree, to commit, push and hand the
area over with `yw claim narrow <item> --area …` (MCP `yw_narrow`). One feature claim's areas waited for from one
debt claim share one conversation. The area moves to the feature claim once no other member's claim holds it, in the
transaction that lets the last one go — the narrowing, the debt claim's completion, release, takeover or merge, the
removal of its member — and the feature claim's holder is told. A debt claim in review is not asked until it is worked
on again. Two features, or debt work asking a feature, keep the plain refusal; who takes over the debt in the files
handed over is the team's own rule. A claim keeps the kind it was made with: to change it, release and claim again
(`yw takeover --debt` or `--feature` names the kind of a taken-over claim).

The same 30-second sweep that applies the slots applies what time changes here, for every project served here with a
claim that waits for an area: an area whose debt claim went stale is handed over, a feature claim gone stale stops waiting and the
debt holder is told the request no longer stands, and a request that waited the project's `yield_escalates_after`
(30 minutes unless the settings say otherwise; 5 minutes to 24 hours) without the area being handed over is escalated
once to the project's `arbiters` and the debt holder, or added to an escalation of that item that stands. **For an
escalation to reach anybody, the project needs at least one arbiter who is a member of it, other than the member whose
claim waits.** Without one, the server logs *requests to hand areas over waited past the project's limit and reached no
arbiter: name arbiters in the settings*, the log records `yield_unescalated`, and the request is not tried again; it
still stands, and the area still moves once the debt claim lets it go. A failure to sweep one project is logged (*the
waiting areas of a project could not be swept*) and the other projects are swept all the same.

The rule that only a feature claim waits for an area is kept by the service; the database keeps one waiting claim per
area of a project, but cannot check the kind, which lives in another table than the waits.

## Stale claims released

The same 30-second sweep releases, in every project served here, each working claim that went the project's
`release_after` without
a sign of its own work (an edit made under it, a push of its branch, claiming it again): its item is open again, an
area another claim waits for moves to that claim, the log records `released_stale`, and yw tells the holder in the
claim's conversation. A claim in review is never released this way. `release_after` is a top-level setting, 1 to 90
days and longer than the project's `stale_after`; it defaults to 7 days, or to one day more than `stale_after` when that
is 7 days or longer, so settings written before the setting existed keep parsing. A project with no claim due is read
and left without a write. A failure to sweep one project, its stored settings not parsing included, is logged (*the
claims of a project could not be swept*) and the other projects are swept all the same.

## Idle areas given back

The same sweep gives back, from each live claim (worked on and seen within `stale_after`, or in review), every area it
held for the project's `idle_area_after` with no sign of the claim's work in it: the area's clock (when the claim
declared or gained it, moved by every later declaration of it, every edit of the claim in it and every sweep that
finds the claim's footprint keeping it) is older than that,
no path of the claim's stored footprints falls in it, and the footprint of its repository, when there is one, is not
truncated. The claim holds the area no more, the grants given in it end, an area another claim waits for moves to that
claim, the log records `areas_returned`, and yw tells the holder in the claim's conversation. When the claim was last
seen stays as it was, so a claim whose areas went back still reaches the release rule. Only a claim with an area whose
clock is past the delay has its footprints read. An area kept that way has its clock restarted, which is written, so
its footprints are not read again until the delay has passed once more; a project with no area past the delay is left
without a write.
`idle_area_after` is a top-level setting, 1 to 90 days, 7 days by default. The upgrade that brings area clocks starts
the clock of every area held then at the time the migration runs, so nothing is given back for the time before it.

## What yw decides on its own

yw settles from what it stores, never from the text of a message, three questions it used to leave to people.

- **Grants.** A request for a grant (`POST /v1/grant-requests`) is decided on the holder's behalf at once, in the
  transaction that asks it, and then by the same 30-second sweep while it is not settled. yw looks at the holder's live
  claim that holds the area and grants when that claim is in review, when the area is idle on it by the rule above, or
  when the claim has a footprint in the area's repository, none truncated, and no path of it lies in the area. Otherwise
  the request waits the project's `grant_after` since it was asked and is granted then; the holder may grant it sooner.
  The grant is the holder's (`from` is the holder, and it ends as the holder's grants end); its `decided` and the
  `granted` event name why yw gave it (`in_review`, `idle`, `untouched` or `waited`), and yw writes the reason, the
  grant's id and how to revoke it in the request's conversation; when it grants at once, the asking message itself is
  `normal` and does not count toward the asker's `raised_per_hour`. yw decides a request once: one it granted, one the
  holder answered with a grant for its item, one whose grant was revoked, one whose claim has ended and one whose holder
  holds the area through no claim any more (they released the claim or narrowed the area away; a holder whose claim
  only went stale keeps it) are settled and never judged again, so an asker whose holder holds the area again later
  asks again. A request a revoke between the same two claims stands against is left to the holder for good: yw never
  grants it, its asking message says so instead of promising a grant after the wait, and the holder's inbox and their
  agent's brief mark it. It is still settled as any other once its claim ends or its holder holds the area through no
  claim, and once the revoke stops applying because the holder holds the area through another claim, so the holder is
  not shown it on a claim the revoke does not reach. A request for another item of a member the holder granted the area
  to lapses while that grant is in force. Once the grant ends, the request is judged again with its wait timed from when
  it was asked: yw grants it at the next sweep if `grant_after` has passed since then, and once it has otherwise,
  unless it closes or a revoke leaves it to the holder.
- **Wide claims' announcements.** yw acknowledges an announcement for its holder by the same test, judged for every
  area of the holder it names, and by the same wait. A holder whose claim is in review is announced to as well, and
  yw acknowledges that at once. The grants it makes are the holder's, with the reason as their `decided`. One a
  revoke stands against is left to the holder: yw never acknowledges it, says so once in its conversation, and
  settles it once the revoke stops applying. One whose wide claim ended, or whose holder
  holds none of its areas through any claim, is closed and settled, left to the holder or not: yw stops judging it,
  and the holder may still acknowledge it. A holder
  who holds a closed announcement's area again, or whose grants from yw's acknowledgement ended with their claim, is
  sent a new announcement.
- **Which of two colliding claims lands first.** For a shared file or a contract, the claim in review lands before a
  claim at work, then the claim whose item has the higher priority, then the older claim. Claims that share a pull
  request land in one merge, so each counts with the highest priority and the earliest claim time among them. The order
  is stored on the overlap, and the sweep works it out again so that a claim entering review or a priority change shows.
  Both holders are told when which claim lands first changes, or the order becomes or stops being a tie; a new reason
  for the same order is stored without a notice. When the rule ties, yw raises it with the project's `arbiters` itself,
  in nobody's name, reaching both holders, or adds it to an escalation of the same item that already stands: **name at
  least one arbiter** for a tie to reach anybody. Without one, both holders are told to agree between them. Ties need
  the same state, the same priority and the same claim time, so they are rare.

`grant_after` is a top-level setting, 1 minute to 1 day, 10 minutes by default. Clients older than 0.1.11 cannot read
it, so the server serves them the settings without it, as for the settings above.

**Undoing a grant yw gave.** The holder, or an admin for any grant, revokes it with `yw revoke-grant <id>` (MCP
`yw_revoke_grant`, or `DELETE /v1/grants/{id}`). The id is in the message yw wrote in the request's or the
announcement's conversation, and in the `granted` or `wide_granted_by_ack` event of the log (`GET /v1/events`). A revoke
sticks: yw never again gives that member that area on that holder's behalf while both claims last; only the holder
can. The `grant_revoked` event names who revoked it (`by`).

A failure to sweep one project is logged (*the requests for grants of a project could not be swept*, *the overlaps of a
project could not be swept*) and the other projects are swept all the same.

## Work handed on at a tracker state

A project whose tracker has a state meaning "the work is with someone else now", such as a column where the change waits
to be checked, can let that state free the claim's areas without ending the claim:

```toml
free_areas_at = ["Ready for QA"]
```

When an import (`PUT /v1/items`) moves a claimed item into one of these states from a state not listed (or from none),
the claim, worked on or in review, gives up every area it holds and stops waiting for every area it waits for, and keeps
its item. The grants given in those areas end, an area another claim waits for moves to that claim, the log records
`areas_handed_on`, and yw tells the holder in the claim's conversation. When the claim was last seen stays as it was.
The claim completes as before when the tracker closes the item. Only the item's own tracker does this: the batch names
its `source` and lists the item with its `source_status`, which is compared exactly as the importer sends it (an
importer that reads a board sends the item's status there). An item that already sat in a listed state, a blocker row,
a listing without a state and an item the same batch closes hand nothing on, so a claim taken while its item sat in
such a state keeps its areas, and repeating a batch does nothing more. `free_areas_at` is a top-level setting, a list
of states of 1 to 40 characters, each named once (a state named twice is `invalid_settings`); it is empty by default,
so nothing changes until the settings name a state.

Clients older than 0.1.11 cannot read `release_after`, `idle_area_after` or `free_areas_at`, so the server serves them
the settings without them (as `GET /v1/me` leaves out what an older client cannot parse; see
[client versions](#client-versions)): setting them is safe before every member has updated. A server rolled back to a
build without them cannot read settings that name them: remove them from the settings before rolling back.

## Sessions woken while they wait

A member's session that waits for its person can be woken by a pushed message on a host that can do it, when the
session opted in ([hosts.md](hosts.md#waking-a-session-that-waits-for-its-person)). Nothing is configured on the
server. What it sees of such a session:

- the session is registered with `push: true` and registered again every minute while it runs;
- it registers under the label of the session's hooks when its host names that session, so the hooks and the
  push are one session to the server;
- it holds one event stream open, which counts towards the 8 streams a member may hold and the 128 the server
  serves; a stream the server refuses (`429`, `503 too_many_streams`) is opened again at the next five-minute sweep;
- it claims each delivery with `POST /v1/messages/{id}/deliver` (or the offer route), as the background sync of the
  hooks does, and reads `GET /v1/inbox` when the stream says something arrived, when a stream opens with no event to
  go on from, and every five minutes;
- a message about a work item is kept for 60 seconds for the session that holds the item's claim, when that session
  can be woken and was seen within three minutes; other sessions of the member are answered `409 reserved`
  meanwhile, and are not counted as having delivered it;
- it pushes only while the session waits for its person (its hooks stamp each turn's end), only `high` or `urgent`
  messages whose acknowledgement grants nothing and slot offers, at most three wakes per sender in fifteen minutes;
  everything else is the hooks' to show, and so is a push nothing showed was seen within five minutes.

## A pilot's figures

Before a whole team works with yw, a few people try it for a while, and their admin reads `GET /v1/stats` (`docs/api.md`
lists every field): claims, takeovers, stalled slot holds, escalations and slot waits from the log, and with them the
grants by who decided and how long their requests waited, the orders yw stored for colliding claims and ties, and
how long pull requests' conflicts took to resolve, which tune `grant_after` and the other delays; the refusals,
answers without the server and sessions run switched off that members' machines counted; how long each hook took on
each person's machine; and what agents and the integration reported. The figures are read in a transaction that only
reads, page by page, so reading them holds up no heartbeat or edit check.

- **What each machine counts.** The guard counts, per project and per day (UTC), every refusal by its kind (another
  member's area, a missing claim, a slot needed, a frozen ref, a protected branch — of a shell command and of
  `yw check --push` apart), every answer it gave without the server, and every session that ran with `YW_OFF` set,
  once, on the day it was first seen so. A hook never waits to count: it writes each count as one small file of its
  own in the project's state on the machine (`cache/<scope>/report.spool/`), with no lock and without syncing it to the
  disk, and marks a session counted as switched off with a file in `report.spool/sessions/`. The spool holds at most
  5000 counts; a count past that is dropped, so a machine that never syncs cannot fill its disk. `yw sync`, and a
  command that reads the refusals (`yw feedback`), folds the spool into `report.json` beside it, under that file's
  lock, writes it durably in one step, and then deletes the files it counted; a fold that stops between the two counts
  nothing twice, as `report.json` names the files it counted. The counts are kept for a week, as counts and kinds only:
  never a path, a command line or a work item; the sessions counted stay on the machine. A part of `report.json` this
  yw cannot read — a kind or a shape a newer one wrote — is kept and written back; a file that is not JSON at all is
  moved aside as `report.json.unread`.
- **The edits let through without asking.** The guard answers most edits from its cache, and never asks about a path
  no area governs, so the server rarely sees an edit check during steady work. A hook therefore records each edit it
  let through without asking in the project's state on the machine (`cache/<scope>/edits.spool/`): one empty file for
  each area an edit was let through in, named by the repository and the area, and one named `outside` once an edit
  was made in a path no area governs; never a path, a command line or a work item. A hook makes the file with no lock
  and without syncing it to the disk, and leaves it alone when it is there, so the spool never holds more files than
  the project has areas, and one. The next heartbeat carries what the spool held (at most 200 areas, the others stay
  for the next one), and the files it read are deleted once the server accepted that heartbeat; a heartbeat that
  failed leaves them. The server attributes each reported edit to a claim by the rule of an edit check, and that is
  what keeps the claim live: a heartbeat without this record refreshes no claim.
- **How long hooks take** is the machine's own timing record (`hooks/timings.json` in the state directory, which
  `yw doctor` reads too), one histogram per hook adapter that ran (`neutral`, or the host's adapter) and hook event,
  measured from the start of the hook's process to its last step. A run switched off is left out of it. A hook that
  finds another one writing it leaves its own run out rather than wait, and the file is not synced to the disk. Every
  report the machine sends carries it.
- **The machine's id.** The first report makes a random 128-bit id for the machine and keeps it in the state directory
  as `machine-id`; the server keeps each report by member, machine id and day, so a renamed machine keeps one report a
  day and two machines of one name keep two. The id also goes with each report of a managed run and with what
  `yw run listen` says, so that the Kanban screen finds the machine a run works on. Only the member themselves can read
  it there. Deleting the file makes the machine a new one: until a run reports again, the board does not know that this
  machine works on it.
- **The checkout key.** The first heartbeat or edit check that names a checkout makes 32 random bytes and keeps them in
  the state directory as `checkout-key`, readable by its user only. The checkout tokens the client sends are keyed with
  it, and it never leaves the machine. A key file other users can read is not used, so no checkout is named until its
  mode is fixed. Deleting the file gives every checkout a new token; the server forgets the old ones as they go stale.
- **Each session's heartbeat.** `cache/<scope>/heartbeats.json` holds when each agent session last sent a heartbeat
  from this machine, by a digest of its host and session id. A session's entry goes when the session ends, and every
  entry once it is older than the project's `stale_after`. A `cache/<scope>/heartbeat` file left by an older client is
  no longer read and may be deleted.
- **Each session's last sync start.** `sessions/<scope>/sync-started-<digest>` holds when a background sync was last
  started for one agent session, by the same digest of its host and session id; a hook starts no heartbeat-only sync
  for that session within fifteen seconds of it. The file goes when the session ends. `cache/<scope>/sync-started`
  holds when the sync that does everything due was last started, and only that moment spaces such a sync.
- **Refusal ids and feedback.** Each refusal is shown with a short id of six hexadecimal digits (`refusal r-7f3a51`),
  so the agent can say it was wrong: `yw feedback false-refusal r-7f3a51 --reason …` (MCP `yw_feedback`). A
  conflict an agent resolved by hand while rebasing is told the same way, `yw feedback conflict <file> --reason …`;
  the server keeps the area the file lies in, never its path. The server checks nothing about a refusal's id: the
  figures count what members report. A reason is one line of at most 280 characters (`--reason -` reads it from
  standard input); it is kept as written for 90 days, with the events, and shown to its member and the admins.
- **How the counts travel.** A heartbeat of the background sync carries every day whose counts changed since they were
  last sent, and a day whose hook durations alone changed once that day is over or an hour after it was last sent; a
  day the server does not answer as accepted is sent again later, and one not sent within the week its machine keeps is
  not reported. A hook never waits for it, and a hook switched off makes no call at all; so after a refusal or a
  switched-off session, the next command of the command line starts a sync that sends it: `login`, `whoami`, `status`,
  `items`, `ready`, `dep`, `new`, `claim`, `takeover`, `release`, `done`, `check` (the pre-push check only while the
  guard is on), `grant`, `ask-grant`, `send`, `inbox`, `thread`, `read`, `ack`, `escalate`, `feedback`, `slot` and
  `admin`. `sync`, `mcp`, `self-update`, `hook` and `doctor` start none. Such a sync that fails for another reason than
  an unreachable server holds the next one back for ten minutes, until one succeeds; it does not count as the start the
  hooks space theirs from.
- **Switching the guard off.** `YW_OFF=1` in the environment of an agent's session makes every hook answer with no
  objection and no call, and makes `yw check --push` let every push go without a word; the command line keeps
  working. The session is counted on the machine, once, and shows in the next report as `switched_off`, so a switch
  left on is seen rather than hidden.
- **Who reads what.** The figures are the admins'. A member reads their own `hook_reported` and `feedback_given` events
  on the log and the streams, nobody else's. Feedback carries the reason its member wrote; ask the team to keep paths,
  command lines, credentials and customers' data out of it.
- **A report the server cannot read** is left out and logged as a warning (*a report of a heartbeat was left out*, with
  the member's id and why); the heartbeat is applied all the same, so a client of another version never loses its
  presence over its reports.

## Restoring

A restore is offline and never replaces a database: it writes a new file. It refuses while a server holds the target
(see the lock file below), and refuses a target, or a `-wal` or `-shm` file by its name, that exists. A target named
`yw.db` or `dibs.db` is held under both names: a restore to `/data/yw.db` also refuses while a server serves
`/data/dibs.db` in place of a missing `yw.db`.

```sh
docker compose stop yw
mkdir -p data/old && mv data/yw.db* data/old/
docker compose run --rm yw restore /snapshots/yw-20261019T215526.072Z.db --to /data/yw.db
docker compose up -d yw
```

**A deleted project in a snapshot.** A snapshot from before the deletion began holds the project in use, and it is
served again. One taken during the 7 days holds the deletion too. When its time ran out since, the server erases the
project as soon as it starts, so keep it between the `restore` and the `up`:

```sh
docker compose run --rm yw admin project keep widgets
```

A restore brings back every project of the snapshot as it was then, not one of them.

The snapshot is copied under a hidden name beside the target, opened there and brought up to the current schema, and
only then renamed to the target, so the target appears whole and migrated or not at all. The snapshot is never written
to. To keep the old database in place instead, restore to another path and point `YW_DATABASE` at it in `.env`.

The [code graphs](#code-graphs) are not in a snapshot. A server that finds no file of them begins with an empty one, and
the next publication of each branch fills it. The commands above move the file aside with the database, since its name
begins with `yw.db` too. When `YW_CODE_DATABASE` names another file, move that one aside as well: it is of a later state
than the database.

## Moving a project to another server

One command writes a project to a file on the server it leaves, and one reads that file on the server it comes to. A
project kept on your own server can so join a team's when people join it. The people who run the two servers do this
together; members only change the address their checkouts use.

After the export the project on the first server can only be read. Its members still open the pages and read the
status, the inbox and the claims there, with a notice of where the project went. Every change of its work is refused
with `409 project_moved`, from a member and from the operator's commands alike, so the two servers never both change one
board.

**What moves:** the project's name and colour, the settings, the members with their yw tokens (as hashes, so each member
keeps the token they have), the items with their fields, labels, files, holds, notes with the reactions to them, links,
evidence and dependencies, which items each member follows, what news they read, what texts they saved for themself and
which steps they took to their first run, the claims and grants, the conversations, the event log, the slots and
worktree holds, where the managed runs stand and the id and name of the machine each is on, what each run is called, its
member's note about it and names for its sessions, which runs they pinned, put away and looked at, what the tracker read
and wrote, and the members' GitHub tokens when both keys are given. The numbers of items, members and conversations stay
the same, so a comment that names item 12 still does. The numbers of events and of tracker actions change.

**What does not:** browser sessions, invitations, the members' notification channels with what was sent on them, what
the managed runs did step by step, what they changed, what they took, the sessions of their agents, what they were
started with, how their open pull requests differed from what they knew, what their members said to them with the
pictures, and why they stopped, which only the member who ran them may read, the stories of their changes with the
pictures, what members asked of their machines in the browser, and the search index, which the other server makes again
within seconds of the import. A run still at work tells the other server its story with its next report. The story of a
run that is over does not come back.

### Before you start

- Both servers run a release that has `admin project`. Upgrade and restart the server the project leaves **before** the
  export: a server process of an older release does not know that a project can have moved, and goes on changing it.
- The other server's release is the same or newer. An export of a newer release is refused there.
- A project that is to be deleted is not exported: take that back first (see [Delete a project](#delete-a-project)).
- Choose a quiet time for a large project. While the import copies, every other change on that server waits, and one
  that waits longer than 5 seconds fails. Files count: 1 GB of them took 6 seconds to import on a laptop. The disk of the
  database needs room for the project twice while the import runs.
- A project whose files hold more than `YW_FILES_LIMIT` of the other server moves whole, and takes no new files there
  until enough are removed.
- To keep the members' GitHub tokens, have the key files of both servers at hand (see [The key file](#the-key-file)).
  Hand the first server's key over separately from the export: the key opens the tokens in it.

### Export it

Run this in the directory of `compose.yml` on the server the project leaves. `widgets` is the project, and
`https://yw.example.com` is the address members open the other server at:

```sh
sudo install -d -o 65532 -g 65532 -m 700 data/move
docker compose exec yw /yw-server admin project export widgets --to /data/move/widgets.yw --moved-to https://yw.example.com
```

```
Wrote the project 'widgets' to /data/move/widgets.yw (872448 bytes). On the other server, yw-server admin project import reads it.
From now on the project can only be read here. A member who changes something is told that it moved to https://yw.example.com.
The file holds the project's conversations, the notes members wrote about their runs, and its members' tokens, the yw tokens hashed and the GitHub tokens encrypted. Hand it over like a secret, and delete it once it is imported.
```

The server keeps running. `--moved-to` takes the scheme and the host only, and may be left out when the address is not
known yet. To add it later, export again to another file with `--moved-to`: an export never replaces a file. Import one
of the files and delete both.

The export refuses, and leaves the project as it was, while a write to GitHub waits to be sent or a pass over GitHub
runs. Let the server finish and run it again; the sentence says what is left, or when the pass ends at the latest (15
minutes after it began). If the tracker was turned off while writes waited, nothing sends them: apply the settings with
the `[tracker]` table again, let the writes finish, then export.

### Import it

Copy the file to the other server over an encrypted connection, and place it, with the first server's key file when you
use it, in a directory the container reads. In the directory of that server's `compose.yml`:

```sh
sudo install -d -o 65532 -g 65532 -m 700 data/move
sudo install -o 65532 -g 65532 -m 400 widgets.yw data/move/widgets.yw
sudo install -o 65532 -g 65532 -m 400 source.key data/move/source.key
docker compose exec yw /yw-server admin project import /data/move/widgets.yw --source-key /data/move/source.key
```

```
Imported the project 'widgets' with 2 members and 1 item.
In each repository of the project, set server to the address of this server and project to "widgets" in .yw.toml, and commit it. Each member then runs yw login there with the yw token they have. Until a checkout has the new address, the edits made in it are not coordinated.
Encrypted 2 GitHub tokens again under the key of this server.
Notification channels do not move. A member who had one sets it again with yw notify slack, yw notify telegram or yw notify email.
```

- **`--as <slug>`** gives the project another name. It is needed when that server has a project of the same name; an
  import never adds to a project that exists.
- **Without `--source-key`**, or on a server without `YW_TOKEN_KEY_FILE`, the project comes without its GitHub tokens
  and the output names the members who store theirs again with `yw tracker token set`. Until the member named as `reader`
  has, yw reads nothing from GitHub for the project.
- An import stores the whole project or nothing, and the file is never written to. A server that has the project
  already, under any name, refuses it.

Then delete the copies on both servers and wherever else the file or the key went:

```sh
sudo rm -r data/move
```

Both commands make a hidden copy while they work, beside the export (`.widgets.yw.exporting-0`) or beside the database
(`.yw.db.importing-0`), and remove it when they end. One that was killed leaves its copy, which holds the same
conversations: look with `ls -A data data/move` and delete it when no such command is running.

An export marks the project as moved before it writes the file. One that was killed, or that failed and says so, can
leave the project read-only with no file written: export it again, or, when no server imported any file of it, give the
move up with `admin project reopen` (see [Taking a move back](#taking-a-move-back)).

An import into a path where no database stands makes one, so a mistyped `YW_DATABASE` would put the project into a
database no server uses: the command says on standard error when it made one. If it was not meant, delete that file and
import again.

### After the move

1. In each repository of the project, set `server` and `project` in `.yw.toml` to the new address and name, and commit
   it. Until a checkout has that commit, its edits go through with a warning and nobody on the new server sees them.
   The worktrees of a pool go by the checkout that lends them, so pull the commit there.
2. Each member signs in there with `yw login` and the yw token they have.
3. Point an integration that runs under an `importer` token at the new server; its token stays the same.
4. Members set their notification channels again, and store their GitHub token again when the import named them.

The copy on the first server stays as it was exported, except for the steps of managed runs and what they changed:
these do not move, and the retention deletes them there at their date. No sweep, tracker pass, notification or other retention runs on it: its
claims and slots stay held, and conversations that the new server removes after 180 days remain. Search there may miss
what changed in the last seconds before the export.

Once the project works on the other server, delete the copy. This cannot be undone:

```sh
docker compose exec yw /yw-server admin project delete widgets --now
```

Without `--now` the copy stays for 7 more days. What follows is for a copy that you keep.

The members' GitHub tokens, encrypted under that server's key, and the addresses of their notification channels stay on
it too. A member deletes theirs from a checkout that still names the first server, with `yw tracker token clear` and
`yw notify off <kind>`, where `<kind>` is `slack`, `telegram` or `email`. That changes nothing on the new server: a GitHub
token that came with the project stays in use there until the member deletes it there too.

Every yw token the members had at the export still reads the copy, also after it is rotated or revoked on the new
server. To shut a member out of it, here `bob`, give them a new token there that nobody is handed. A project that can
only be read takes no new token, so it is reopened for that moment, with the server stopped: a running one would change
the project, and write to its GitHub board, while the new server serves it. Every project of this server is out of reach
meanwhile. Run this in the directory of `compose.yml`:

```sh
docker compose stop yw
sudo install -d -o 65532 -g 65532 -m 700 data/move
docker compose run --rm yw admin project reopen widgets
docker compose run --rm yw admin token rotate widgets bob
docker compose run --rm yw admin project export widgets --to /data/move/again.yw --moved-to https://yw.example.com
```

Start the server again only when the last command has written its file, since until then the project can be changed
here. If it was refused, run it again. Then delete the file, which nobody imports:

```sh
sudo rm -r data/move
docker compose up -d yw
```

### Taking a move back

```sh
docker compose exec yw /yw-server admin project reopen widgets
```

The first server then serves the project again and its members can change it. Do this only when no server has imported
the file, and delete the file: two servers would otherwise each change a board of their own. A project that was
imported cannot move back onto a server that kept its old copy, since that server has it already.

A project whose [deletion](#delete-a-project) was asked for on the first server is still to be deleted after that. The
command then says when it is erased and that `yw-server admin project keep widgets` keeps it. Run that before you
delete the file: until then the file may be the only copy that stays. When the erasing has begun, the command is
refused. Keep the file then, unless another server imported it.

A snapshot of the first server taken before the export holds the project as it was then, so restoring one makes the
project writable there again. Export it once more after such a restore, and delete that file.

## Upgrading

1. Read the release's notes, on GitHub or in [`CHANGELOG.md`](../CHANGELOG.md): *Upgrading* says what to do.
2. Take a snapshot: `docker compose exec yw /yw-server admin snapshot`.
3. Set `YW_VERSION` in `.env` to the new release, then `docker compose pull && docker compose up -d`.

**0.1.1 and protected tags.** A server of 0.1.1 accepts tag rules in `protected_refs`; clients older than 0.1.1 are
served the settings without them and judge no tag (see [Pull requests and the integration](#pull-requests-and-the-integration)).
Upgrade the server first, then the clients, and add a tag rule only once every member runs 0.1.1; the plugin of 0.1.1
names 0.1.1 as its `min_binary`, so a plugin that updated ahead of its binary says so once per session.

**0.1.2 and branch patterns.** A server of 0.1.2 accepts branch patterns, `refs/heads/<prefix>*`, in `protected_refs`
and in a slot's `freezes`; clients older than 0.1.2 are served the settings and the slots without them, and judge only
the branches named exactly (see [Pull requests and the integration](#pull-requests-and-the-integration)). Upgrade the
server first, then the clients, and add a pattern only once every member runs 0.1.2; the plugin of 0.1.2 names 0.1.2 as
its `min_binary`.

**0.1.3, asking for a grant and claiming a done item again.** A server of 0.1.3 answers `POST /v1/grant-requests`
and lets a done item its tracker still has open be claimed again; neither changes the schema. Clients older than 0.1.3
have no `ask-grant` and simply never call the route. Upgrade the server first, then the clients; the plugin of 0.1.3
names 0.1.3 as its `min_binary`, since its workflow tells agents to ask with `yw_ask_grant`.

**0.1.4, a fix in the runtime.** Tokio 1.54.0, which 0.1.2 and 0.1.3 run on, could free a timer while the runtime
fired it (RUSTSEC-2026-0384); the server's event stream ticks on such a timer. 0.1.4 runs on 1.54.1 and changes nothing
else: upgrade the server, and the clients when convenient.

**0.1.5, an admin's token running an integration's job.** A server of 0.1.5 counts an admin's calls to the routes an
integration's job makes as integration calls, so a forge job run under an admin's own token no longer leaves the
project reported silent. Only the server changes: upgrade it; the clients may stay.

**0.1.6, grant requests in the brief.** A server of 0.1.6 records each grant request (migration 12, a new table) and
answers the requests waiting for the caller's decision under `grant_asks` in `GET /v1/inbox`; a client of 0.1.6 lists
them in the session brief with the command that gives each. Older clients ignore the field, and a 0.1.6 client reads no
requests from an older server. Upgrade the server first, then the clients.

**0.1.7, the way to a held area.** A client of 0.1.7 says, under other members' claims that hold areas in the session
brief and at the end of a claim refused because an area is held, how to ask the holder for a grant: claim the item
without that area, then `yw ask-grant`. Only the client and the plugin's workflow text change: set
`YW_LATEST_CLIENT` to 0.1.7; the server may stay.

**0.1.8, a grant tells its grantee.** A server of 0.1.8 starts a conversation in the grantor's name when a grant is
given, addressed to the grantee and about their item, so that it reaches the session working under their claim; a
request for a grant says that giving it tells the asker. No migration. The client's `yw_grant` describes it. Upgrade
the server, then set `YW_LATEST_CLIENT` to 0.1.8.

**0.1.9, a pool of worktrees for a member's agents.** A server of 0.1.9 migrates the database (migration 13,
`0013_worktree_holds.sql`, a new table of worktree holds) and serves `GET /v1/worktrees`, `POST /v1/worktrees/take`,
`POST /v1/worktrees/release`, `POST /v1/worktrees/beat`, `POST /v1/sessions/{id}/end` and
`POST /v1/admin/worktrees/force-release`; its sweep ends silent holds beside the slots, and the rail of the web pages
lists them under *Worktrees held* (see [Worktrees](#worktrees)). Older clients never call the routes. On deploy:

1. Take the snapshot, as for every release: migrations only go forward.
2. Upgrade the server. Nothing is configured on it, and a project whose members declare no pool is unchanged.
3. Once the 0.1.9 client binaries are published, set `YW_LATEST_CLIENT` to 0.1.9 and restart the server. Leave
   `YW_MIN_CLIENT` alone: a pool is declared only in the repository's git directory (`.git/yw/worktrees.toml`), and a
   pool worktree is marked in its own git directory, so no table about a pool is ever in a `.yw.toml`. A client of
   0.1.8 never sees one, and reads every `.yw.toml` as before.

The plugin of 0.1.9 names 0.1.9 as its `min_binary`, because its hooks now ask yw for a worktree and tell it when an
agent or a session ends. A plugin that updated ahead of its binary says so once per session; until the binary follows,
the worktree a session asks for is the one its host makes itself, and the hooks that tell yw an agent or a session ended
are skipped. A client of 0.1.9 ahead of its server is served `404` on the worktree routes and does the same: a worktree is
the host's own, its signs of life and session ends are dropped, and the server is not asked again for a day. Upgrade the
server before the clients.

What a member sets up, once per checkout that should lend worktrees: a `[worktrees]` table in the repository's git
directory, `.git/yw/worktrees.toml` (`count`, `prepare` and `reset`, and `idle` and `idle_after` to stop an unused
environment; see the README), mode `0600` since it holds commands. A file there is never tracked, pulled or part of a
branch, so a command in it is only ever the member's own; the checkout's `.yw.toml` stays committed or local as before,
and yw never acts on a `[worktrees]` table found in it. And a
schedule, such as launchd, systemd or cron, that runs `yw worktree upkeep` in the checkout every five minutes. A
scheduled job starts without the person's shell, so it must be given the `PATH` and the container-runtime settings
(`DOCKER_HOST` or `DOCKER_CONTEXT`) that the `idle` command needs; without them the environment is not stopped, and
`upkeep` says which worktree it could not stop. Worktrees are prepared on the first take that finds none prepared.

**0.1.10, a session's own work, shell and tool server are that session's.** No migration and no new route: every
change is in the client. A worktree's sign of life names the session and agent that left it, so a take is kept out
only by another holder's work, and a worktree the taker's own session works in is offered last instead of never. When
the agent host names the session a process runs in, `yw mcp --host <host>` and `yw worktree take`/`release` from
the session's shell act as that session, and after the host starts a new session in the same process (`/clear`) they
follow it, through a record the hooks write in `host-processes/` of the state directory (on Windows the tool server
keeps the session it was started for). On deploy: upgrade the server as for every release (nothing changes on it),
then, once the 0.1.10 client binaries are published, set `YW_LATEST_CLIENT` to 0.1.10. The plugin stays at
`min_binary` 0.1.9: its hooks ask nothing new.

**0.1.11, a claim's branch keeps where it was learned from.** The migration forgets every branch claims recorded and
the radar built on them (footprints and overlaps); the log and the conversations stay. A branch is then recorded only
from what a newer client sends: a checkout token, a named branch, a pull request's head, a pool worktree's branch. An
older client's heartbeats and edit checks still answer as before, but the `repo` and `branch` they send without a
checkout token are ignored, so its claims record no branch and see no overlap until it is upgraded. Upgrade the
server, then publish the 0.1.11 client binaries and set `YW_LATEST_CLIENT` to 0.1.11 straight away, so the radar comes
back as members update.

**0.1.11, one conversation per claim, and the server ends what is over.** Four migrations: 15 adds a table that
links each claim to its conversation (it goes with its conversation, and conversations that exist stay as they are),
16 adds a clock to each area a claim holds, started at the upgrade for every area held then, so the first areas can go
back 7 days after the upgrade at the earliest, 17 marks when a session was ended, so an ended session no longer
counts as at work (every session that exists stays open), and 18 records what yw decides on a holder's behalf: who
decided each grant (every grant stored before was its holder's), when a request was settled, the announcements yw
acknowledged, the revokes that stick and the order of each collision (none is stored before). Five things change with
the release:

- **A heartbeat no longer keeps a claim alive.** A claim lives by its own work: it goes stale `stale_after` after its
  last edit made under it, push of its branch or renewal, or while its pull requests wait, and the server's sweep
  releases it `release_after` after that. The same sweep gives idle areas back (`idle_area_after`). Edits the guard
  let through without asking the server reach it with the next heartbeat (see [a pilot's figures](#a-pilots-figures),
  *The edits let through without asking*).
- **yw writes everything about a claim into one conversation** for its holder, and people's messages are counted
  apart from yw's own.
- **A project that wants a tracker state to free a claim's areas names it in `free_areas_at`** (the team's importer
  sends the board's Status as `source_status`). That makes a per-person job that does the same unnecessary.
- **yw decides grants, wide claims' announcements and the order of collisions on its own** (see
  [What yw decides on its own](#what-yw-decides-on-its-own)). A request for a grant or a wide claim's announcement
  its holder answered in its conversation before the upgrade is left to the holder: yw never grants or acknowledges
  it on their behalf, since the text they answered said nothing was granted until they gave it, and settles it once it
  closes. One nobody answered, announcements
  included, is decided like a new one at the first sweep: granted or acknowledged then if it passes the test or was
  sent more than `grant_after` ago, and otherwise once `grant_after` has passed since it was sent. A request whose
  holder by then holds the area through no claim is closed at that sweep, and never granted. At the same sweep every live collision gets its first
  order, and both holders get a `high` notice saying which claim lands first. A take-over's reason is optional from
  0.1.11 on.
- **A pull request that does not merge cleanly is told to its claim's holder**, in the claim's conversation at `high`,
  with what to do and the recipes of the repository's `regenerate` rules. A pull request already reported as not
  merging cleanly before the upgrade is not told until it is reported merging cleanly and then conflicting again, or
  until a claim records it anew.

What the client version changes, so set `YW_LATEST_CLIENT` to 0.1.11 at the upgrade:

- **Every member updates (`yw self-update`).** A heartbeat from a client released before 0.1.11 refreshes no claim,
  and its hooks report no edits, so such a member's claims stay live only by the edit checks that reach the server (the
  first edit after a lull), by pushes and by renewals, and can go stale in the middle of work. The plugin's
  `min_binary` is 0.1.11 for that reason: with an older binary installed, a session starts with the message to run
  `yw self-update`. Consider setting `YW_MIN_CLIENT` to 0.1.11 once the team has updated.
- **A person's message reaches a session between tool calls at any importance** only once members run the new client:
  an older client filters the delivery list the server offers down to raised messages and acknowledgement requests, so
  it drops a person's normal message.
- **The heartbeat answer keeps `refreshed`**, so older clients keep decoding it.
- **A new client against an older server** shows every unread conversation as from people, since that server leaves out
  the fields that split the unread messages.
- **The new settings may be set before members update.** The server serves a client older than 0.1.11 the settings
  without `release_after`, `idle_area_after`, `free_areas_at` and `grant_after`, and its hot-file rules without their
  `recipe`, so such a client shows no recipe with a regenerated file's note.

`release_after` defaults to 7 days, or to one day more than `stale_after` when that is 7 days or longer, so no stored
settings stop parsing at the upgrade.

**0.1.12, telling a member outside their sessions.** A server of 0.1.12 migrates the database (migration 19,
`0019_notifications.sql`, new tables for each member's channels, the notifications made for them and their sends; no
row that exists changes) and serves `GET /v1/me/notify`, `PUT` and `DELETE /v1/me/notify/{kind}` and
`POST /v1/me/notify/confirm`. On deploy:

1. Take the snapshot, as for every release: migrations only go forward.
2. Upgrade the server. With no channel configured nothing else changes, and its start logs *no notification channel is
   configured*.
3. To turn channels on, set `YW_PUBLIC_URL` and the settings of each channel you want (see
   [Notifications](#notifications)), and restart the server. A member is told only about what began waiting after
   their first channel was confirmed, so nothing that waits from before is sent at the upgrade.
4. Once the 0.1.12 client binaries are published, set `YW_LATEST_CLIENT` to 0.1.12 and restart the server.

`yw notify` and the `yw_notify` tool come with the 0.1.12 client; an older client never calls the routes. A 0.1.12
client ahead of its server answers *the yw server at … is older than this client and does not serve this request*.
The plugin's `min_binary` stays 0.1.11: an agent sets a channel only when its person asks for one.

**0.3.0, work items, search and the tracker.** A server of 0.3.0 migrates the database (migrations 20 to 27, in
`0020_work_items.sql` to `0027_forge_writes.sql`: the fields, order, holds, notes, links and evidence of an item, its
search index, members' GitHub tokens, the writes to GitHub and what the passes read) and, once, on its first start after
the migrations, gives each item the place in the queue the ready list gave it, marks the events kept for good (see
[How long records are kept](#how-long-records-are-kept)) and indexes them by the items they name. Every setting
stored by 0.2.x stays valid, and every item, claim and conversation stays as it was. On deploy:

1. Take the snapshot, as for every release: migrations only go forward, and a 0.2.x server refuses the migrated database.
2. Upgrade the server. The image carries the embedding model, so items are found by their meaning as well as their
   words from the first start (see [Matching by meaning](#matching-by-meaning)); the index fills in the background, and
   until it has, items are found by their words.
3. The tracker is off: nothing is written to GitHub, read from it or published until a `[tracker]` table is applied. To
   turn it on, give the server a key file (`YW_TOKEN_KEY_FILE`), have the members store their tokens, then follow
   [Turning the tracker on](#turning-the-tracker-on). `YW_TOKEN_KEY_FILE`, `YW_GITHUB_API_URL`, `YW_EMBED_MODEL_DIR`
   and `YW_EMBED_THREADS` are new and optional.
4. Once the 0.3.0 client binaries are published, set `YW_LATEST_CLIENT` to 0.3.0 (see [Client versions](#client-versions)).
   Until a client updates it has none of the item commands.

The plugin of 0.3.0 names 0.3.0 as its `min_binary`, because its workflow tells agents to read, edit, hold, link, search
and publish items with commands and tools an older binary lacks. A plugin that updated ahead of its binary says so once
per session; update the binary with `yw self-update`.

An item's history is kept for good from 0.3.0 on, where earlier releases removed every event after 90 days; events
removed before the upgrade are gone. Going back to 0.2.x means restoring the snapshot taken before the upgrade onto the
older release: the items, settings, tokens and writes made since are not in it.

**0.4.0, one pull request on several claims, and moving projects.** A server of 0.4.0 migrates the database
(migration 28, `0028_moved_projects.sql`: two columns on the projects that say whether and where one moved; migration 29,
`0029_shared_pull_requests.sql`: a merged pull request is kept once for each item it delivered). Every project, item,
claim and merged pull request stored before stays as it was, and nothing is configured. On deploy:

1. Take the snapshot, as for every release: migrations only go forward, and a 0.3.x server refuses the migrated database.
2. Upgrade the server. From its first start a member records one pull request on each of their claims it delivers; a
   server of an earlier release refuses the second claim with `pr_recorded`, whatever the client. Both servers of a
   move run 0.4.0 before the first export (see [Moving a project to another server](#moving-a-project-to-another-server)).
3. The 0.3.0 clients may stay, since their requests are the same. Members whose agent host is the one 0.4.0 adds (see
   [Agent hosts](hosts.md)) need the 0.4.0 client for its hooks. Once its binaries are published, set `YW_LATEST_CLIENT`
   to 0.4.0 (see [Client versions](#client-versions)).

An integration may stay too: the answer to a report of a merge or a close keeps `matched`, `item` and `claim`, and adds
`claims`. The plugin's `min_binary` stays 0.3.0: its hooks and tools ask nothing new of the binary.

**0.4.1, secrets for programs, and a member's own writes to GitHub.** There is no migration and nothing to configure,
and going back to 0.4.0 needs no snapshot. On deploy:

1. Upgrade the server. From then on the author of a `blocked` or `failed` write to GitHub retries or cancels it
   themselves (`yw tracker retry`, `yw tracker cancel`), with the client they have. A server of an earlier release
   refuses anyone but an admin, whatever the client.
2. Once the release's binaries are published, set `YW_LATEST_CLIENT` to 0.4.1 (see [Client versions](#client-versions)).
   The 0.4.1 client brings `yw secret` (see [Secrets for programs](secrets.md)). The server takes no part in it, so a
   member may run `yw self-update` before the server is upgraded.
3. Each member who wants `yw secret` then installs its host process on their own Mac, from a checkout of the tag
   `v0.4.1`. It needs macOS 27 or newer.

The plugin's `min_binary` stays 0.3.0. Its text for agents names `yw secret`, which an older binary answers as a command
it does not know.

**0.5.0, runs with verified publication, from a pool, up to the checks on their pull request.** A server of 0.5.0
migrates the database (migration 30, `0030_issue_labels.sql`: a write to GitHub may add a label to an issue; migration
31, `0031_run_claims.sql`: a claim names the run that holds it). Upgrade the server first.
Older servers lack the review handoff, settlement and run claim calls. A standalone run can
otherwise publish a pull request and fail to hand it off. The upgrade is also the cure when
`yw run log <run>` shows `review_handoff_refused run_review_changed` for an item you still hold. Then
use `yw run resume <run>`.

1. Save the current server image digest and take a [snapshot](#snapshots). Verify that the
   current image can [restore](#restoring) the snapshot into a separate empty directory.
2. Upgrade the server and verify its health. For pools check the run capabilities endpoint
   with a signed-in client. Retain the previous image and snapshot together.
3. Once the release's binaries are published, set `YW_LATEST_CLIENT` to 0.5.0 (see [Client versions](#client-versions)).
   Install the matching client and hook executable on each machine that will run agents.
   Check `yw run preflight` from the checkout. The settings in `.git/yw/run.toml` stay local.
4. If rollback is needed, stop the new server and preserve its database before restoring the
   snapshot with the previous image. Account for newer writes before resuming service.

**0.5.1, a run outlasts a lost connection and an agent that breaks off.** The schema and the server's calls are those of
0.5.0, so going back to 0.5.0 needs no snapshot. The change is in the client. On deploy:

1. Upgrade the server. Runs on 0.5.1 clients work on while it restarts; a run on a 0.5.0 client stops when it misses the
   server, so let such runs end first.
2. Once the release's binaries are published, set `YW_LATEST_CLIENT` to 0.5.1 (see [Client versions](#client-versions)).

**0.6.0, a run brings the base in, and tells a failure of the machine from one of the work.** The schema and the server's
calls are those of 0.5.1, so going back to 0.5.1 needs no snapshot. The change is in the client. On deploy:

1. Upgrade the server.
2. Once the release's binaries are published, set `YW_LATEST_CLIENT` to 0.6.0 (see [Client versions](#client-versions)).
3. Look at the commands of `[[run.prepare]]`, `[[run.checks]]` and `[[run.before_push]]`. One that exits with status 75
   for a reason of the work is now run again and then ends the run; give it another status
   (see [Tell a failure of the machine from a failure of the work](#tell-a-failure-of-the-machine-from-a-failure-of-the-work)).
4. To use `bring_in_base`, let the runs of older clients end and upgrade the client on every machine that shares the
   checkout first. A client of 0.5.1 or older does not know the key and refuses `run.toml` with it, also in the middle of
   a run. Before you go back to such a client, take the key out.

**0.7.0, the questions of a run are answered in the browser or in Telegram.** The server migrates the database (migration
32, `0032_run_question_delivery.sql`: who gets questions on which channel, and which message asked what). Going back to
0.6.0 therefore needs the snapshot taken before the upgrade. On deploy:

1. Take a [snapshot](#snapshots) and upgrade the server. A 0.6.0 client works with it as before.
2. Once the release's binaries are published, set `YW_LATEST_CLIENT` to 0.7.0 (see [Client versions](#client-versions)).
   `yw run --wait-for-answers` and `yw run watch` need a 0.7.0 client and a 0.7.0 server.
3. For answers in Telegram, set up the bot (see [Messages and escalations](#messages-and-escalations)). Each member then
   links a chat with `yw notify telegram` and turns on **Question alerts** on `/ui/questions`. Nobody gets questions on
   a channel before that, linked or not.
4. Rotating or revoking a member's token now unlinks that member's notification channels, email and Slack included. Tell
   members to confirm theirs again after a rotation.

**0.7.1, a run keeps its work through more faults around it.** Only `yw run` and `yw worktree list` change, so
upgrading the client is enough: the server needs no upgrade and no snapshot, and a client of either version works with
a server of the other. On every machine that runs agents:

1. Let the runs under way end, then `yw self-update`.
2. Look at `reruns` in `[run.ci]`: a check that GitHub cancelled now uses it too, not only one that failed.

**0.8.0, a Kanban board, runs from the browser, and files on items.** The server migrates the database (migrations 33 to
50: managed runs with their steps, changes, stories and pictures, what a machine is asked for from the browser,
subtasks, files, comments that can be changed, reactions, followed items and their news). Going back to 0.7.1 therefore
needs the snapshot taken before the upgrade. On deploy:

1. Take a [snapshot](#snapshots), and verify that the current image can [restore](#restoring) it into a separate empty
   directory. Look at the free space of the disk: files and the pictures of runs are kept in the database, so every
   snapshot holds them too. `YW_FILES_LIMIT` says how much one project may hold, 1 GB when it is not set
   (see [Files](#files)).
2. A proxy of your own in front of the server has to let a body of 10 MB through and wait 2 minutes for it. The Caddy
   files of `deploy/` need no change.
3. Upgrade the server before any client. A 0.7.1 client works with it as before. What a run did, changed and printed
   reaches the board only from a 0.8.0 client.
4. Once the release's binaries are published, set `YW_LATEST_CLIENT` to 0.8.0 (see [Client versions](#client-versions)).
5. On every machine that runs agents, let the runs under way end, then `yw self-update`. A client of 0.7.1 or older
   refuses a `run.toml` that names profiles, pipelines or views, so add those only once every machine that uses the
   checkout is upgraded
   (see [Update yw before you add pipelines](#update-yw-before-you-add-pipelines)).
6. A member who wants to start runs from the board keeps `yw run listen` running in the checkout. Nobody can start a run
   on a machine where it does not run (see
   [Who can start a run on your machine](#who-can-start-a-run-on-your-machine)).

An issue yw opens on GitHub is now assigned to the login it is opened under.

The web pages need Chrome or Edge 123, Firefox 125 or Safari 17.5, or a newer version. The plugin's `min_binary` stays
0.3.0. Its text for agents names `yw file`, `yw unlink` and `--parent`, which an older binary answers as commands it
does not know.

**0.9.0, labels, checks of finished work, and how runs work changed from the browser.** The server migrates the database
(migrations 51 to 55: saved texts, what a check of an item's work came to, labels, what members keep of their runs, and
whether a machine shows how its runs work). Going back to 0.8.0 therefore needs the snapshot taken before the upgrade.
On deploy:

1. Take a [snapshot](#snapshots), and verify that the current image can [restore](#restoring) it into a separate empty
   directory.
2. Upgrade the server before any client. A 0.8.0 client works with it as before.
3. Once the release's binaries are published, set `YW_LATEST_CLIENT` to 0.9.0 (see [Client versions](#client-versions)).
4. On every machine that runs agents, let the runs under way end, then `yw self-update`, and start `yw run listen` again
   where it ran. Settings change only a machine whose `yw run listen` is of 0.9.0.
5. A client of 0.8.0 or older refuses a `run.toml` with `branch_prefix` or `template = "own"`. The form in Settings
   writes both, so use those two fields only once every yw on that machine is upgraded (see
   [Change how runs work from the browser](#change-how-runs-work-from-the-browser)).
6. A row of `[[run.pipelines]]` follows the labels an item has in yw as well as those of its GitHub issue. Every member
   can put a label on an item, so look over the rows of each machine.

Words that a browser tab of 0.8.0 kept unsent are not found after the upgrade: send them first.

**0.9.1, a conversation in the Inbox is shown whole again.** Since 0.8.0 the messages of a conversation were moved to the
right and cut at the edge of their panel. Only the server's pages change, so upgrading the server is enough. There is no
migration: going back to 0.9.0 needs only its image. A 0.9.0 client works with it as before, and a client of 0.9.1 does
the same as one of 0.9.0.

**0.10.0, sessions of an agent, releases that a person approves, and the code graphs of a team.** The server migrates the
database (migrations 56 to 73: what a machine lets its member change and shows of itself, pictures in what a run is told,
the sessions and the starting points of runs, invitations, signing in by mail, the first steps of a member, and proposed
releases). It also keeps the graphs that members publish in a new file beside the database (see
[Code graphs](#code-graphs)). On deploy:

1. Take a [snapshot](#snapshots), and verify that the current image can [restore](#restoring) it into a separate empty
   directory. Going back to 0.9.1 needs that snapshot.
2. Look at the free space of the disk that holds the database, or name a file on another disk in `YW_CODE_DATABASE`.
   `off` keeps no graphs. The file is in no snapshot and needs no backup.
3. A proxy of your own in front of the server has to let a body of 2 MiB through and wait 30 seconds for it, and has to
   take an address of 24 KB. The Caddy files of `deploy/` need no change.
4. On a server that sends mail, members may sign in with a link once they turned that on in their settings. Set
   `YW_MAIL_SIGN_IN=off` when you do not want this (see [Signing in by mail](#signing-in-by-mail)).
5. Upgrade the server before any client. A 0.9.1 client works with it as before, without the new actions. `yw code
   publish` and `yw explore --repo` need a server of 0.10.0. The graph of a checkout needs none. Once the release's
   binaries are published, set `YW_LATEST_CLIENT` to 0.10.0 (see [Client versions](#client-versions)).
6. On every machine that runs agents, let the runs under way end, then `yw self-update`, and start `yw run listen` again
   where it ran. Its member changes commands, worktrees and agent tools from the browser only when it is started with
   `--commands-from-browser` (see [Runs asked for in the browser](#runs-asked-for-in-the-browser)).
7. An older yw refuses a `run.toml` with `copy`, `[[run.clean_up]]`, `environment`, `tool_servers`,
   `[[run.tool_servers]]`, `[[run.extensions]]`, `[[run.executors]]`, `on` or a check with `extension`. Use these only
   once every yw on that machine is upgraded. A `base` that is no branch, such as `HEAD`, `origin/HEAD`, a tag or a commit, is refused now.
8. An older yw does not go on with a run that has a second session, another agent, a review that was asked for, a start
   from a pull request or from another run, an answer in place of a pull request, or a check by an extension. It may leave
   such a run out of `yw run status`. Nothing is lost: go on with it with 0.10.0.
9. A client older than 0.10.0 refuses a settings file with `code` or `recipients`, and is shown the project's settings
   without them. From the first use of either, change the settings with 0.10.0 only.
10. Every member reads every graph that is published, unless the settings of the repository name its `readers`. Name them
    before the first publication of a repository that not every member may read (see [the settings](api.md#settings)),
    and keep them in the settings file: a file without them, applied later, opens the graph to every member.
11. Have a job publish the default branch after each merge (see
    [Publish from continuous integration](code-graph.md#publish-from-continuous-integration)). Until something is
    published, questions about the code of the team find nothing.

These things change without anybody's doing:

- Where the project's `tracker` table has yw read GitHub, an open pull request whose branch or title names an item by its
  number is recorded on its author's claim of that item. *Take back…* beside it in the window of the item undoes that.
- `yw-server admin member remove` refuses to remove the only admin of a project, and a new token for an admin withdraws
  the invitations they made.
- yw did not keep the GitHub login of a member who was removed before the upgrade. Look on GitHub yourself before you
  retry one of their comments or issues.

The schema is migrated by the server when it opens the database, so a start on a new release migrates the file.
Migrations only go forward: a server refuses a database that a newer release has migrated, so going back from a release
that migrated the schema means restoring the snapshot taken before the upgrade onto the older release; what changed
after the upgrade is not in that snapshot.
`yw-server migrate` migrates a database file without serving, offline.

### Two spellings of one ticket

From the release that keeps `gh` references in lower case, a database whose items include two references that differ
only in case (`gh:Acme/Web#3` and `gh:acme/web#3`), or a `gh` reference that is not `owner/repo#number`, is refused by
the migration, which names the references; nothing is changed and the server does not start. The two items are two
records of one ticket, and only a person can tell which one carries the work. Merge them by hand on the stopped server,
after a snapshot:

```sh
sqlite3 yw.db "SELECT project_id, id, external_ref, status FROM items
                 WHERE lower(external_ref) = lower('gh:acme/web#3');"
```

Keep one id (`<keep>`), the one with the claim or the conversations, and move what names the other (`<drop>`) onto it,
in one transaction:

```sql
BEGIN;
UPDATE threads SET item_id = <keep> WHERE project_id = <p> AND item_id = <drop>;
UPDATE grants SET item_id = <keep> WHERE project_id = <p> AND item_id = <drop>;
DELETE FROM shared_paths WHERE project_id = <p> AND item_id = <drop>;
DELETE FROM claims WHERE project_id = <p> AND item_id = <drop>;
DELETE FROM items WHERE project_id = <p> AND id = <drop>;
COMMIT;
```

A reference of another shape is corrected in place (`UPDATE items SET external_ref = 'gh:acme/web#3' WHERE …`) or
given a scheme of its own (`note:…`). Then start the server again; the migration lowers the remaining `gh` references.
The event log keeps the dropped id where it already named it.

Upgrade the server before the clients, then move the clients with `YW_LATEST_CLIENT` and `YW_MIN_CLIENT` (see
[Client versions](#client-versions)). A stop is graceful on `SIGTERM`: the server stops accepting connections, ends the
event streams, gives requests in flight 10 seconds, finishes a snapshot it is writing, checkpoints the write-ahead log
and closes the database. The compose file allows 20 seconds.

## Upgrading from dibs

0.2.0 is the first release under the name `yw`; up to 0.1.12 the program was called `dibs`. Every published name
changes:

| What | Up to 0.1.12 | From 0.2.0 |
|---|---|---|
| Command line, server | `dibs`, `dibs-server` | `yw`, `yw-server` |
| Server image | `ghcr.io/hryvinskyi/dibs` | `ghcr.io/hryvinskyi/yw` |
| Database in the image | `/data/dibs.db` | `/data/yw.db` (an existing `dibs.db` is served, see below) |
| Environment variables | `DIBS_<X>` | `YW_<X>` |
| Checkout file, git directory | `.dibs.toml`, `.git/dibs/` | `.yw.toml`, `.git/yw/` |
| Config and state directories, keychain service | `dibs` | `yw` |
| Member tokens | `dibs_…` | `yw_…` |
| Snapshots | `dibs-<time>.db` | `yw-<time>.db` |
| Agent host plugin and its tools | `dibs`, `dibs_<name>` | `yw`, `yw_<name>` |
| Release archives | `dibs-<version>-<target>` | `yw-<version>-<target>` |

**What keeps working.** Every old name keeps working in 0.2.0, and stays until a later release removes it. A 0.2.0
release also carries each archive under the old name, so `dibs self-update` of 0.1.x finds it; 0.1.x downloads from
the repository's old address, `https://github.com/hryvinskyi/dibs/releases`, which GitHub redirects to this one. The `dibs`
command runs `yw`. `DIBS_<X>` is read when `YW_<X>` is unset or empty. A `.dibs.toml`, `.git/dibs/`, a `dibs` config
or state directory and a login stored under `dibs` are used where no `yw` one exists, and are never moved or renamed.
The server accepts `dibs_` tokens and clients that name themselves `dibs/<version>`, and keeps `dibs-<time>.db`
snapshots in the same series as `yw-<time>.db` ones (see [Snapshots](#snapshots)). The names in the HTTP API, the event
log, the database schema and the web UI's cookies do not change. For the rename itself, server and clients may be
upgraded in either order.

**Pull request statuses keep the context `dibs`.** A project that names no `context` under `[pr_status]` still posts its
status as `dibs`, so a repository whose branch protection requires the check `dibs` goes on merging. A later release
renames that default together with the other published names, and its notes will say so.

### The server

1. Take a snapshot: `docker compose exec dibs /dibs-server admin snapshot` (the service name of your compose file).
2. If your environment sets `DIBS_DATABASE` at all, even to `/data/dibs.db`, or sets `DIBS_SNAPSHOT_DIR` to anything
   but `/snapshots`, rename it to `YW_DATABASE` or `YW_SNAPSHOT_DIR`, with the same value, first. The new image sets
   `YW_DATABASE=/data/yw.db` and `YW_SNAPSHOT_DIR=/snapshots` itself, and a server that finds a `DIBS_` one set to
   another value refuses to start with status 2 and says *YW_DATABASE and DIBS_DATABASE are set to different values,
   and only YW_DATABASE would be read*. Every other `DIBS_` variable may stay; the server logs a warning that names its
   new name, once.
3. Change the image to `ghcr.io/hryvinskyi/yw:0.2.0` and keep the volumes, then pull and start it.
4. Read the start-up log. When the volume holds `dibs.db` and no `yw.db`, the server serves `dibs.db` and logs *the
   configured database does not exist; the one beside it under the older name is served*, with the file's path. The
   file is never renamed. Without that line, it serves the file `YW_DATABASE` names.

**Restoring a snapshot** writes the file `--to` names, and the server serves the file the start-up log names. While it
serves `dibs.db`, stop it and restore into a new file. `--to /data/yw.db` is one: a `yw.db` that exists is served, so
the server serves the restored file with no change to `YW_DATABASE`, and `dibs.db` stays where it is. Any other path
needs `YW_DATABASE` pointed at it, as [Restoring](#restoring) describes. A `yw.db` changes the way back to 0.1.x
(below).

**Secrets of the repository**, for whoever publishes releases from a copy of it: the workflows read
`YW_RELEASE_SIGNING_KEY` and `YW_DENYLIST`, or `DIBS_RELEASE_SIGNING_KEY` and `DIBS_DENYLIST` when the new ones are not
set. Adding the new names is optional.

### Members

1. Run `dibs self-update`. It installs 0.2.0, and the first command run as `dibs` afterwards adds `yw` beside it; on
   macOS and Linux `dibs` then becomes a link to `yw`.
2. In the agent host, install the `yw` plugin from the marketplace the `dibs` plugin came from, then uninstall the
   `dibs` plugin. The README's [agent hosts](../README.md#agent-hosts) section has the commands. Until the switch, the
   start of each session says to make it.
3. Start a new session. `yw doctor` shows whether the plugin is installed.

When `dibs self-update` could not write `yw` beside `dibs`, the session's brief says to install `yw` with the install
script; `DIBS_INSTALL_DIR` chooses its directory when `YW_INSTALL_DIR` is not set.

### Going back to 0.1.x

**The server.** 0.2.0 adds no migration, so 0.1.12 opens a database 0.2.0 served. Start the old image with
`DIBS_DATABASE` set to the file 0.2.0 served: `dibs.db`, unless a `yw.db` was created (a new volume, or a restore into
`yw.db`). The old image opens `/data/dibs.db` and nothing else, and creates an empty one when it finds none. Then:

- members who signed in under 0.2.0 hold a `yw_` token, which 0.1.12 refuses; they sign in again;
- 0.1.12 neither lists nor prunes the snapshots named `yw-…`, until 0.2.0 runs again.

**A member's machine.** `yw` cannot self-update to 0.1.x, since 0.1.x published no `yw-` archives. Run the install script
of the 0.1.x release, and name that release: without `--version` it installs the latest, which also carries a `dibs-`
archive.

```sh
curl -fsSL https://github.com/hryvinskyi/yardwright/releases/download/v0.1.12/install.sh | sh -s -- --version 0.1.12
```

On Windows, set `$env:DIBS_VERSION = '0.1.12'` before running that release's `install.ps1`. Then install the `dibs`
plugin again.

0.1.x reads only the old names: `.dibs.toml`, `.git/dibs/`, and the `dibs` config and state directories. `yw` uses a
`yw` one wherever it exists, so where only the `yw` one exists, rename it to the old name; where both exist, the `yw`
one is the one in use: move the `dibs` one aside first, then rename. A login stored under `yw` is not read by 0.1.x:
sign in again with `dibs login`.

## The lock file

A server holds `<database>.lock` (`/data/yw.db.lock`) for as long as it runs, as an exclusive advisory lock on that
file. `restore` and `migrate` take the same lock while they run, so they refuse a database a server is serving, and a
second server refuses it too: *another process holds the database*. A restore into `yw.db` or `dibs.db` also takes the
lock of the other name beside it (`/data/dibs.db.lock`), creating that lock file when it is not there. The operating
system releases the lock when the process ends, however it ends, so a crashed server leaves nothing to clean up. The
lock file itself stays and is reused; do not delete it while a process runs. The file of the [code graphs](#code-graphs)
has a lock of its own beside it (`/data/yw.db.code.lock`). The `admin` commands only read and write
rows through SQLite and do not take it, which is why they work against a running server.

Keep the database on a local disk. Locks and SQLite's write-ahead log are unreliable on network filesystems.

## The GHCR package

The first push creates `ghcr.io/hryvinskyi/yw` as a **private** package, and it stays private until its visibility is
set: until then `docker pull` fails for everyone not logged in to `ghcr.io` with a token that may read packages. After
the first release, open the package on GitHub (the repository's *Packages* section, then *Package settings*) and change
its visibility to public. The image carries the `org.opencontainers.image.source` label, which connects the package to
the repository.

## Troubleshooting

| Symptom | Cause |
|---|---|
| The server exits at start with *the database … could not be opened* | The `/data` directory is not writable by user `65532`. |
| *another server, a restore or a migration holds the database* | Another process has the database; stop it. |
| The server exits at start with *YW_PUBLIC_URL is not set* | A notification channel is configured; set the address members open yw at. |
| The server exits at start with *the … channel could not be set up* | The sentence says why: for email, most often `YW_SMTP_FROM` is not a mail address. |
| Members linking Telegram never get an answer from the bot | The bot has a webhook set, or another program reads its messages: remove the webhook (`deleteWebhook`) and give yw a bot of its own. Or the message was sent 15 minutes or more before the server read it (the server was down): the member sets the channel again and sends the new code. |
| A member asked for a link to sign in, and no mail came | Most often the address is not allowed to sign them in: they sign in with their token and look under *Signing in by mail* in *Settings*. Else see the log for *a link to sign in was not sent*, and [the limits](#signing-in-by-mail). |
| *Signing in by mail* is not in the web *Settings* | The server has no `YW_SMTP_HOST`, or `YW_MAIL_SIGN_IN` is `off`. |
| A member's channel shows `broken` | The channel answered that the address is gone. The member sets it again with `yw notify`. |
| A client reports a `429` with `too_many_attempts` | Ten failed sign-ins from one address within a minute. If every client shares one address, the proxy's, `YW_TRUST_PROXY` and `YW_TRUSTED_PROXIES` are not set as above. |
| On one computer, `yw` or a hook goes on telling of a claim or a message that the web pages do not show | What it remembers of the project there is out of date, for example after a [restore](#restoring). In a checkout of the project there, run `yw doctor --reset-state` (see [What yw remembers](../README.md#configuring-a-client)). |
| *Stop listening…* is not at a machine in the web *Settings* | The yw that listens there is too old: `yw self-update`, then start `yw run listen` again. *Check this machine…*, *Look at the project…*, *Commands…*, *Worktrees…* and *Agent tools…* need `--commands-from-browser` as well. |
| A machine listens again right after *Stop listening…* | A service starts it whatever its exit status: see [Keep a machine listening with a service](#keep-a-machine-listening-with-a-service). |
| A client reports `503` with `too_many_streams` | A member holds 8 event streams open, or the server 128. |
| A member reads that the project's files hold as much as they may (`files_full`) | Files were removed too seldom, or the limit is too low: remove some, or raise `YW_FILES_LIMIT` and restart the server (see [Files](#files)). |
| Under a field in which a person types `@`, the page says *No files: … could not list them* | Git did not list the files of that checkout within 5 seconds, or failed. Run `git status` there: it names what is wrong, or shows that Git is slow in this repository. |
| A client is answered `503` with `code_graph_unavailable` | The server keeps no code graphs (`YW_CODE_DATABASE=off`), or it cannot use their file: the log says why (see [Code graphs](#code-graphs)). |
| A file never arrives, and the page or `yw file add` says that no answer came | A proxy in front of the server refuses a body of 10 MB, or closes a request that takes longer than it allows (see [Files](#files)). |
| Now shows an *Integration* card, *The pull request integration has been silent since …* | Claims wait in review, or pull requests get a status, and no `importer` token has called for 15 minutes: the worker is down, its token was revoked, or it cannot reach the server. Merges complete no claims until it calls again. |
| An integration reports `410` with `cursor_expired` | It was off for longer than the log keeps most events (90 days; an item's history stays); it reads the state again and follows the log from `after=0`. |
| The web pages cannot sign in | The session cookie is `Secure`: use the pages over HTTPS (or `localhost`). |
| The web pages have no colours, or black text on a transparent ground, or the menu of a card on the board does not open | The browser is older than the pages need. They work from Chrome and Edge 123, Firefox 125 and Safari 17.5 on. |
| A session opted into pushes hears a message only at its next tool call | Its host did not load the push for the session (see [hosts.md](hosts.md#waking-a-session-that-waits-for-its-person)), or the member holds 8 event streams already and the tool server falls back to reading the inbox every five minutes. |
| The server exits at start with *the token key file … holds N bytes* or *… may be read or written by others* | `YW_TOKEN_KEY_FILE` names a file that is not 32 bytes, or that its group or others can read or write. Make it again (see [The key file](#the-key-file)) and `chmod 400` it; a new key means every member stores their token again. |
| A token route answers `409 tracker_off` | The server has no `YW_TOKEN_KEY_FILE`, or this build cannot check a token with GitHub; the message says which. |
| `yw tracker token set` is refused with `token_scope_missing`, `token_login_taken` or `token_login_mismatch` | The token lacks `repo` or `project` (`gh auth refresh -s project`), another member stores a token of that GitHub login or is recorded with it, or the login differs from the one recorded for the member (see [Whose token makes a call](#whose-token-makes-a-call)). |
| Settings with a `[tracker]` table are refused | The sentence names what is wrong: `tracker_token_missing` names the admin or the reader who has no usable token, *The board has no field …* names what the board lacks (see [Turning the tracker on](#turning-the-tracker-on)). |
| Writes stay `waiting_for_token` in `yw tracker status` | Their author has no token GitHub takes. They store one with `yw tracker token set`; the writes then run at the next pass. |
| `yw tracker status` says the ingest or the forge stopped because the reader has no usable token | The member the `[tracker]` table names as `reader` stores a token with `yw tracker token set`; the next pass reads again. |
| Every change to a project is refused with `project_moved`, *This project moved to …* | The project was exported to another server. Members set `server` in `.yw.toml` to the address named and sign in there (see [Moving a project to another server](#moving-a-project-to-another-server)). If it did not move after all, run `admin project reopen`. |
| Every change to a project is refused with `project_ends`, *This project is to be deleted: …* | An admin or the operator had it deleted. Until the time named, an admin keeps it with `yw admin project keep` or the button at the top of any page (see [Delete a project](#delete-a-project)). |
| A token that worked is `unauthorized` for everybody of a project, and `yw-server admin project keep` answers *there is no project* | The project was deleted and is erased. It is only in the snapshots taken before (see [Restoring](#restoring)). |
| A person reads *This link lets nobody join* | The invitation was used, withdrawn or is older than 7 days, or the link was not copied whole. Make another (see [Invite a person](#invite-a-person)). |
| An invitation is refused with `mail_off` | The server has no `YW_SMTP_HOST`. Leave the address out, and give the link to the person. |
| Removing a member or changing their role is refused with `last_admin` | They are the only admin. Make another member an admin first, or add one (see [Change a role](#change-a-role)). |
| *New project…* is not on the project's page, and `yw admin project new` is refused with `forbidden` | The server leaves projects to its operator: set `YW_NEW_PROJECTS=admins` and restart it, or make the project with `yw-server admin init`. |
| `admin project export` is refused with *the project has N writes to GitHub that were not sent* | The running server sends them at its next passes; export again once `yw tracker status` counts none. Writes that wait for a token need their author's (`yw tracker token status --all` shows whose is missing). |
| `admin project import` is refused with *the key given for the server the project comes from opens none of the GitHub tokens* | It is not the key the tokens were stored under. Give the first server's key file, or leave `--source-key` out and have the members store their tokens again. |
| `yw-server restore` is refused with *… is an export of one project, not a snapshot* | The file came from `admin project export`: bring it into a server's database with `admin project import`. |
| An importer or an outside forge job is answered `409 tracker_owns_items` or `409 tracker_owns_forge` | The project writes to a tracker, so yw reads the tracker itself. Stop the job (see [Moving a project from an importer to the tracker](#moving-a-project-from-an-importer-to-the-tracker)). |

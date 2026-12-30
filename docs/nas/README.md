# NAS onboarding

This section is about running Lanroll on a NAS: how NAS support is built, how to prepare a NAS, the settings file every NAS uses, and one page per NAS with its supported setup. It also covers extending Lanroll: adding an API, customizing a NAS, testing and performance. For what the server does overall, see the [introduction](../README.md#the-lanroll-server).

| Page | What it covers |
|---|---|
| [Interfaces](interfaces.md) | What the server offers phones and admins, and what every NAS adapter implements |
| [Synology](synology.md) | DSM 7 package: supported setup, install, files, upgrade, limits |
| [QNAP](qnap.md) | QTS and QuTS hero package: supported setup, status, limits |
| [TrueNAS](truenas.md) | Custom app on TrueNAS 24.10 or newer |
| [Unraid](unraid.md) | Docker container from a template on Unraid 6.12 or newer |
| [WD My Cloud](wdmycloud.md) | My Cloud OS 5 app for the EX2 Ultra |
| [Linux with Docker](linux.md) | Any other Linux machine: the generic adapter |
| [Extending and testing](extending.md) | Adding an API, customizing, testing, guardrails and performance, adding a NAS brand |

## How NAS support works

The server's core is the same on every NAS. What differs between brands lives in an **adapter**, one Rust crate per brand in [`server/adapters/`](../../server/adapters/). An adapter answers a fixed set of questions: is this the NAS I know, where may the photo store live, which account owns it, is it exposed by any file share, who is the admin, and what is the home network. The server refuses to start if the adapter can't prove the photo store is private. The full list is on the [Interfaces](interfaces.md) page.

Adapters are compiled into the server, never loaded at runtime, and every adapter must pass the same conformance suite ([`NAS_ADAPTERS.md`](../NAS_ADAPTERS.md)).

| NAS | Adapter | Installed as | Status |
|---|---|---|---|
| Any Linux with Docker | `generic` | Docker container | Available |
| Synology DSM 7 or newer | `synology` | DSM package (`.spk`) | Beta |
| QNAP QTS 5, QuTS hero | `qnap` | QPKG | Beta, developers only |
| TrueNAS 24.10 or newer | `truenas` | Custom app (Docker) | Beta |
| Unraid 6.12 or newer | `unraid` | Docker container from a template | Beta |
| WD My Cloud OS 5 (EX2 Ultra) | `wdmycloud` | My Cloud app (`.bin`) | Beta |

**Beta** means the adapter passes the conformance suite on a simulated copy of that NAS's file system in CI, but hasn't yet passed it on real hardware. It becomes **Available** when someone runs the suite on a real NAS (or the vendor's official virtual machine) and the output is attached to a pull request.

## What you get from a release

Each release ([`RELEASING.md`](../../RELEASING.md)) publishes:

| File | For |
|---|---|
| Container image `ghcr.io/jayskarnam/lanroll:<version>` (also tagged `latest`), for `linux/amd64` and `linux/arm64` | TrueNAS, Unraid, Linux with Docker |
| `lanroll-<version>-x86_64.spk` | Synology on Intel or AMD |
| `lanroll-server-<version>-x86_64-linux-musl` | Running without Docker, for example with systemd |

To build any of these yourself instead, see [Building from source](extending.md#building-from-source).

### Before the first release

If the [Releases page](https://github.com/jayskarnam/lanroll/releases) is empty, there is no `.spk`, no binary and no container image to download, and `docker pull` or `docker run` with `ghcr.io/jayskarnam/lanroll` fails. Build what your NAS needs first, then follow its page:

| Your NAS | Do this first |
|---|---|
| Synology | Build the `.spk` with [Building from source](extending.md#building-from-source) (needs a Linux computer), and use it in the install step that asks for the downloaded file |
| TrueNAS, Unraid, Linux with Docker | Build the image and load it on the NAS with the commands below |
| Linux without Docker | Build the static binary with [Building from source](extending.md#building-from-source) |
| QNAP | Nothing to install yet: the package can't be built ([what's missing](qnap.md#whats-missing-before-qnap-is-supported)) |

To build and load the image, you need Docker on your computer. Check the [NAS's processor](#check-the-nass-processor) first, and use `linux/arm64` below if it is ARM.

*On your computer*, from the repository root:

```sh
cd server
docker buildx build --platform linux/amd64 -f adapters/generic/package/Dockerfile -t ghcr.io/jayskarnam/lanroll:latest --load .
docker save ghcr.io/jayskarnam/lanroll:latest | gzip > lanroll.tar.gz
scp lanroll.tar.gz <NAS account>@<NAS address>:
```

*On the NAS* (without `sudo` if you are `root`), in the folder you copied it to:

```sh
sudo docker load -i lanroll.tar.gz
```

The image now has the name the NAS pages use, so their commands work as written. Skip any `docker compose pull`, which would look for a published image. This hasn't been tried yet on a real TrueNAS or Unraid.

## Before you start

Every install uses two machines, and every step says which one it runs on:
- **On your computer** (a Mac, a Linux PC, or Windows with WSL): where you download Lanroll and, if needed, copy files to the NAS.
- **On the NAS**: where the server runs. You type commands in a terminal on the NAS, opened from your computer with SSH.

Words in angle brackets are values you replace, brackets included: `<NAS address>` becomes, for example, `192.168.1.10`.

### Find the NAS's address and your home network
1. Open your router's admin page, find the NAS in its list of connected devices, and write down its IP address, such as `192.168.1.10`. These docs call it the **NAS address**.
2. Reserve that address for the NAS in the router (a DHCP reservation or static lease), so phones keep finding the NAS where they paired with it.
3. Work out your **home network**. If the router's subnet mask is `255.255.255.0` (the usual one), replace the last number of the NAS address with `0` and add `/24`: `192.168.1.10` gives `192.168.1.0/24`.

### Open a terminal on the NAS
All of these need the NAS's own administrator account. Lanroll doesn't need it once it is installed.

| NAS | Turn the terminal on, in the NAS's web page | Sign in as |
|---|---|---|
| Synology | Control Panel → Terminal & SNMP → Terminal → tick Enable SSH service → Apply | A DSM account in the administrators group, then `sudo -i` |
| QNAP | Control Panel → Network & File Services → Telnet / SSH → tick Allow SSH connection → Apply | An administrator account, such as `admin` |
| TrueNAS | System → Shell (a terminal in the web page), or turn on SSH under System → Services | The admin account made when TrueNAS was installed |
| Unraid | The terminal button (`>_`) at the top right of the web page, or Settings → Management Access → Use SSH | `root` |
| Linux | SSH is usually on already | Your account |

To connect over SSH, *on your computer* run `ssh <NAS account>@<NAS address>`, answer `yes` the first time it asks whether to trust the NAS, and type the password. When Lanroll is running, turn SSH off again unless you use it for something else.

### Check the NAS's processor
*On the NAS*, run `uname -m`:

| It prints | Processor | Container platform | Synology package |
|---|---|---|---|
| `x86_64` | Intel or AMD | `linux/amd64` | `x86_64` |
| `aarch64` | 64-bit ARM | `linux/arm64` | Not built yet |

Any other answer isn't supported yet.

### Docker: who sets it up
Lanroll never installs Docker. Synology and QNAP don't need it; on the others you turn it on once.

| NAS | Docker needed? | What you do |
|---|---|---|
| Synology | No | Nothing |
| QNAP | No | Nothing |
| TrueNAS 24.10 or newer | Yes, built in | Open Apps; when asked to choose a pool for apps, pick one and select Save |
| Unraid | Yes, built in | Settings → Docker → Enable Docker: Yes → Apply |
| Linux | Yes | Install Docker Engine and its Compose plugin from [Docker's install guide](https://docs.docker.com/engine/install/) |

## The settings file

**Every NAS uses the same settings file format.** What differs is where the file is, which adapter section it has, and a few lines that only some NAS need. Each NAS page says where the file is and gives a ready-made starting file.

The file is TOML: each line is `name = value`, text goes in double quotes, lists go in square brackets, and lines starting with `#` are comments. Lines before any `[section]` apply to the server; the lines in the adapter's section (`[synology]`, `[qnap]`, `[truenas]`, `[unraid]` or `[generic]`) apply to that NAS.

| Line | Section | NAS | Meaning | Example |
|---|---|---|---|---|
| `store` | top | All | The photo store folder. Each NAS page sets it; change it only where that page says you may | `"/srv/lanroll"` |
| `phone_listen`, `admin_listen` | top | All | Where the server listens. Leave as they are | `"0.0.0.0:8443"`, `"0.0.0.0:8444"` |
| `phone_address` | top | All | The NAS address and port 8443. It goes into pairing QR codes | `"192.168.1.10:8443"` |
| `adapter` | top | All | Which adapter to use. Set by each package; on Linux it is chosen by detection | `"synology"` |
| `lan_subnets` | adapter | All | Your home network. Connections from anywhere else are dropped | `["192.168.1.0/24"]` |
| `admin_user` | adapter | All | The name you sign in to the admin page with | `"admin"` |
| `admin_password_hash` | adapter | All | The output of `lanroll-server hash-password`. The password itself is never stored | `"$argon2id$v=19$..."` |
| `shares_snapshot` | adapter | TrueNAS | Where the share list written by the root cron job is | `"/shares/shares.json"` |
| `[<adapter>.path_map]` `container`, `host` | own section | TrueNAS, Unraid | How the folder inside the container maps to the NAS folder, so the share check compares NAS paths | `"/data"`, `"/mnt/tank/apps/lanroll"` |
| `storage_roots`, `smb_conf`, `nfs_exports`, `extra_shared_paths` | adapter | Linux | Where the store may go, which share files to check, and folders other services expose | see [Linux with Docker](linux.md) |

An unknown or misspelled line is an error, and the server names it. After changing the file, restart Lanroll.

### Making the admin password hash
Every NAS page has a step that runs `lanroll-server hash-password`. It shows no prompt: type the password you want for the admin page (12 characters or more; it is visible as you type), press Enter, and it prints one line starting with `$argon2id$`. Copy the whole line into `admin_password_hash`, inside the quotes.

## The server's commands

On Synology, QNAP, TrueNAS and Unraid, the package or container runs setup and the server for you at every start; the only command you type is `hash-password`. On Linux you run `init` once.

| Command | Does |
|---|---|
| `lanroll-server init --config <settings file>` | First-time setup: checks the photo store, creates the NAS key and the database, prints the NAS key fingerprint. Safe to run again |
| `lanroll-server serve --config <settings file>` | Runs the server |
| `lanroll-server start --config <settings file>` | `init`, then `serve`: what containers and packages run |
| `lanroll-server hash-password` | Reads a password from the next line and prints its hash |

`<settings file>` is the settings file's path as the server sees it: inside the container for Docker installs. Each NAS page gives the exact path.

## After installing
When your NAS page says the server is running and you have the fingerprint, continue with [Getting started: first-time setup](../getting-started.md#4-first-time-setup-add-a-person-and-pair-a-phone).

<div align="center">

# AxeMobile

Keep an eye on your Bitaxe, NerdAxe and NerdQaxe miners from your PC, your Mac or your Umbrel.

[![Stars](https://img.shields.io/github/stars/IsSasoriDev/AxeMobile?style=for-the-badge&logo=github&color=f97316)](https://github.com/IsSasoriDev/AxeMobile/stargazers)
[![Release](https://img.shields.io/github/v/release/IsSasoriDev/AxeMobile?style=for-the-badge&color=00e5ff)](https://github.com/IsSasoriDev/AxeMobile/releases)
[![Downloads](https://img.shields.io/github/downloads/IsSasoriDev/AxeMobile/total?style=for-the-badge&color=22c55e&label=downloads)](https://github.com/IsSasoriDev/AxeMobile/releases)
[![Latest downloads](https://img.shields.io/github/downloads/IsSasoriDev/AxeMobile/latest/total?style=for-the-badge&color=a855f7&label=latest%20release)](https://github.com/IsSasoriDev/AxeMobile/releases/latest)
[![Issues](https://img.shields.io/github/issues/IsSasoriDev/AxeMobile?style=for-the-badge&color=ef4444)](https://github.com/IsSasoriDev/AxeMobile/issues)

**[Download](https://github.com/IsSasoriDev/AxeMobile/releases)** · **[Umbrel](#umbrel)** · **[Build it yourself](#building)** · **[AxeForge firmware](https://github.com/IsSasoriDev/AxeForge)**

</div>

![AxeMobile dashboard, DTV theme](docs/screenshots/dashboard-dtv.jpg)

Five little miners shouldn't mean five browser tabs. AxeMobile puts them all in one window, keeps
their history, and lets you change pools or clocks without opening each miner's own page.

Version 2 is a full rewrite. It works with miners running my [AxeForge](https://github.com/IsSasoriDev/AxeForge)
firmware and with the stock AxeOS firmware, and it reads and writes both.

## What you get

**The dashboard.** Total hashrate on a gauge, a chart of hashrate, temperature or power from one hour
to thirty days, power and J/TH, best share, shares and rejects. There's also the Bitcoin price, fees, the
chain height, what your fleet would earn on a pay-per-share pool, and how likely it is to hit a block
solo. Every miner tile has a little six-hour trend line.

**A page for every miner.** The same layout as the AxeForge web page: chip and VR temps, power, fans,
the pool it's on, best shares, firmware, uptime, Wi-Fi, and its own history. A row underneath shows
the last 24 hours: average and peak hashrate, average temperature, and uptime.

**Health checks.** Each miner gets a score out of 100 and a plain list of what's wrong, worked out from
what it reports: hashrate below what its chips should do, too many rejected shares, a hot chip or
voltage regulator, low input voltage (a weak PSU or thin cable), weak Wi-Fi, no pool, or rebooting on
its own. The dashboard lists the miners that need a look. Uptime is shown for 24 hours, 7 days and 30
days, and reboots you didn't ask for are counted apart from the ones you sent.

**Reports.** Hashrate, energy, cost, shares, uptime and reboots per day and per miner, for the last 7, 30
or 90 days. Download it as CSV, or the raw readings from the last two days.

**Firmware updates.** AxeMobile checks GitHub for the newest AxeForge, AxeOS and NerdQAxe releases and
marks the miners that are behind, with a link to the release. It never flashes anything itself. You can
turn the check off in System.

**Ctrl+K.** Opens a search box: type a few letters to jump to any page or miner, restart a miner,
open its web page, scan the network or switch theme.

**Swarm.** Add a miner by IP, scan your network for them, or pull in every miner an AxeForge unit
already knows about. Tick several miners to restart them together or give them all the same pool, each
with its own worker name.

**Pools and tuning.** Edit every pool slot, switch AxeForge between failover and split-by-weight, and
push one pool setup to several miners at once. Set frequency, core voltage, fan and target temp, or let
AxeForge auto-tune and restart its search when you want.

**AxePool.** A solo pool built into the app. Point your miners at it and they get their work straight
from your own Bitcoin node. If one of them finds a block, the whole reward goes to the address in its
username, or to the payout address you set. Nothing is shared and nobody takes a fee. The AxePool page
shows each worker's hashrate, shares and best share, your odds, and any blocks you've found, and it
can switch a miner over for you. On Umbrel it uses the Bitcoin Node app, so there's nothing to set
up. On a PC or Mac you give it the RPC address and login of a Bitcoin Core node: your own, or the one
on your Umbrel.

**Alerts.** A notification when a miner drops off, runs hot, loses hashrate, beats its best share or
(fingers crossed) finds a block. Send them to your phone too, through Telegram, Discord or ntfy, with an
optional daily summary of the fleet.

**Automation.** AxeMobile can look after the fleet by itself:

- *Auto-recovery* restarts a miner that's been hashing far below what it should, or sitting without a
  pool, and moves it to a backup pool if a restart doesn't help. It's capped per miner per day, and every
  action shows up in the activity feed.
- *Power schedules* run miners in eco or low power at set hours (quieter at night, say), for the whole
  fleet or one group, and give each miner its own settings back afterwards.
- *Electricity prices* from Nord Pool, aWATTar or Tibber can slow the fleet down while power is expensive.

**Home Assistant.** Every miner (Bitaxe, NerdAxe, NerdQaxe, on AxeForge or stock firmware) shows up in
Home Assistant through MQTT discovery. You get its numbers, health and firmware, and buttons to restart,
back up, pick a power mode (Auto, Full, Eco, Low) and update the firmware. AxeForge miners also get
quiet hours and heater mode. AxeForge 1.5.1 miners that already talk to Home Assistant themselves are
skipped, so nothing shows up twice.

**Firmware updates.** Update one miner or the whole fleet from AxeMobile. AxeForge miners (any board)
update themselves from GitHub. Stock Bitaxe firmware gets `esp-miner.bin` from bitaxeorg, and stock
NerdAxe / NerdQAxe firmware gets the file for its exact board from shufps. Miners go one at a time:
each has to come back mining on the new version before the next starts.

**Efficiency tuner.** Tries a few clock and core voltage pairs at and below a miner's current setting,
measures each, and shows which gives the best J/TH while still hashing at full speed. Works on stock
firmware too. Nothing changes for good until you pick a result.

**Updates for AxeMobile itself.** The desktop app checks GitHub for new releases. On Windows it can
install them by itself; on macOS and Linux it downloads them for you.

**Smart plugs.** Put a miner on an energy-monitoring smart plug and AxeMobile shows what it really
draws at the wall, power supply losses included, and works out J/TH, history and costs from that.
Matter plugs (the Tapo P110M and others with energy monitoring) are read through a Matter Server, the
one Home Assistant uses or `python-matter-server` on its own, and can be paired from AxeMobile with
their Matter code. Tapo energy plugs (P110, P110M, P115) can also be read directly over your network
with your Tapo login, with nothing else to install.

**Groups.** Put miners in groups (rooms, shelves, owners). Each group gets its own totals, and schedules
can target one.

**Config backups.** Every miner's pools and tuning are saved once a day. Restore them after a reflash, or
copy one miner's setup to others.

**The tray.** Close the window and it keeps running next to the clock, or in the menu bar on a Mac.
Hover the icon for a quick look at the fleet, or click a miner in the menu to jump to it.

**Leaderboard.** Join the shared AxeMobile leaderboard (opt-in) and see how your fleet compares, by
verified best share, best share this week, or hashrate. Shares found on AxePool are *verified*: the
server hashes the share's block header itself, so nobody can just type in a big number. The local boards
(your fleet's biggest shares, miners by best difficulty) and 19 achievements are still there. The
leaderboard server lives in [`leaderboard/`](leaderboard/) (Vercel + MongoDB Atlas).

**Luck.** How long until a 1G, 10G or 1T share at your hashrate, each miner's best share today and this
week, luck by day (your best share against the typical best for your hashrate), and a histogram of every
AxePool share by size.

**Earnings and taxes.** What your hashrate would have earned each day on a pay-per-share pool, at that
day's difficulty and Bitcoin price (EUR or USD), next to the power it used. Solo blocks are listed with
their value on the day. Exports as CSV.

**On your phone.** The web UI installs to your home screen as an app (Add to Home Screen; over HTTPS
it also works offline).

**Prometheus.** `/metrics` has every miner's numbers for Grafana. The Umbrel web UI can have its own
password, for when you reach it some other way than through Umbrel.

**The DTV Electronics theme.** The orange-on-black look with the nebula, comets and pulsing cards, a
new black hole intro and a shortcut to the [DTV shop](https://dtvelectronics.com/).

**Mac widgets.** Small, medium and large widgets for the desktop or Notification Center.

Everything is stored on your own machine in a single SQLite file. AxeForge miners with two-factor login
work too: log in once and AxeMobile remembers the session.

| | |
|---|---|
| ![Black hole intro](docs/screenshots/intro-1.jpg) | ![Intro title](docs/screenshots/intro.jpg) |
| ![Miner page](docs/screenshots/miner.jpg) | ![Leaderboard](docs/screenshots/leaderboard.jpg) |
| ![AxeForge theme](docs/screenshots/dashboard-forge.jpg) | ![Pools](docs/screenshots/pools.jpg) |
| ![Ctrl+K search](docs/screenshots/palette.jpg) | ![Umbrel](docs/screenshots/umbrel.jpg) |
| ![Installer](docs/screenshots/installer.jpg) | ![Swarm](docs/screenshots/swarm.jpg) |

## Download

Grab the latest build from [Releases](https://github.com/IsSasoriDev/AxeMobile/releases).

- **Windows:** `AxeMobile-Setup-<version>.exe`. It installs for your user only, so there's no admin
  prompt. It adds Start menu and desktop shortcuts, and you can remove it from Apps & features.
- **macOS:** `AxeMobile-<version>-macOS.dmg`, for Apple silicon and Intel. Drag it to Applications
  and open it once, then add the widget from the widget gallery. The build isn't notarized yet, so the
  first time right-click the app and pick Open.
- **Linux:** the `.deb`, or the `.tar.gz` if you'd rather just run it.

Where your data lives: `%APPDATA%\AxeMobile` on Windows, `~/Library/Application Support/AxeMobile`
on macOS, `~/.local/share/axemobile` on Linux. The System page can export a backup (JSON) or your
history (CSV) whenever you want.

## Umbrel

![AxeMobile on Umbrel](docs/screenshots/umbrel.jpg)

AxeMobile is a community app. In Umbrel go to **App Store → ⋯ → Community App Stores**, paste

```
https://github.com/IsSasoriDev/AxeMobile
```

and install it from there. It needs the Bitcoin Node app, which AxePool gets its block templates
from. Once the node is in sync, point your miners at your Umbrel's IP address on port 3334 with your
Bitcoin address as the username, e.g. `stratum+tcp://192.168.1.20:3334` and `bc1q….rig1`.

It runs the same engine as the desktop app and keeps its data in the app's
folder on your Umbrel. The package itself is in [`axemobile-main/`](axemobile-main).

Not on Umbrel? It runs anywhere Docker does:

```
docker run -d -p 3847:3847 -p 3334:3334 -v axemobile:/data ghcr.io/issasoridev/axemobile:2.4.0
```

For AxePool outside Umbrel, either fill in the node on the AxePool page or pass
`AXEMOBILE_NODE_URL`, `AXEMOBILE_NODE_USER` and `AXEMOBILE_NODE_PASS`.

## How it's put together

The desktop app is written in Rust with [egui](https://github.com/emilk/egui) and draws everything
itself on the GPU, including the black hole. The part that talks to your miners and the database run in the
same process. The Umbrel version runs that same engine as a small server with a React web UI on top.

```
crates/axe-core     talks to AxeForge and AxeOS, polls, stores history, runs AxePool, serves /api
crates/axe-desktop  the desktop app (Windows, macOS, Linux)
crates/axe-setup    the Windows installer
crates/axe-server   the server for Umbrel and Docker
src/                the web UI the server ships
axemobile-main/     the Umbrel package
packaging/          macOS app + widget, Linux .deb / .tar.gz
```

Miner endpoints it uses:

| | AxeForge | AxeOS |
|---|---|---|
| status | `GET /api/status` | `GET /api/system/info` |
| pools | `GET/POST /api/pools` | `PATCH /api/system` |
| tuning | `GET/POST /api/settings`, `POST /api/retune` | `PATCH /api/system` |
| restart | `POST /api/restart` | `POST /api/system/restart` |
| extras | `GET /api/swarm`, `POST /api/otp` | |

While the desktop app is open it also answers `http://127.0.0.1:3848/api/widget` with a short JSON
summary of your fleet. The Mac widget reads it, and anything else on your machine can too.

## Building

You'll need Rust (stable). For the web UI you'll also need Node 20 or newer.

```
# run the desktop app
cargo run -p axe-desktop

# Windows app + installer, ends up in dist-win\
powershell -ExecutionPolicy Bypass -File scripts\build-windows.ps1

# macOS app, widget and DMG, ends up in dist-mac/ (needs Xcode + `brew install xcodegen`)
bash packaging/macos/build-mac.sh

# Linux .deb and .tar.gz, ends up in dist-linux/
bash packaging/linux/build-linux.sh

# the Umbrel/Docker version: web UI + server on http://localhost:3847
npm ci && npm run build
cargo run -p axe-server
```

The **Desktop builds** workflow builds all three platforms on every pull request and attaches them to a
release when one is published. **Build Umbrel Docker Package** builds and pushes the container.

Server settings, if you run it yourself: `AXEMOBILE_PORT` (3847), `AXEMOBILE_BIND` (0.0.0.0),
`AXEMOBILE_DATA` (./data), `AXEMOBILE_WEB` (./dist), and `AXEMOBILE_TOKEN` if you want every API call
to need an `X-Axe-Token` header.

## Say thanks

If AxeMobile saves you some tab juggling, a few sats are always appreciated.

<img src="readmefiles/qrbtc.jpeg" alt="Bitcoin QR code" width="180" />

## License

MIT

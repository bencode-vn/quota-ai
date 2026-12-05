# Quota AI

A tiny macOS **menu bar app** that shows the usage limits of your **Claude** (Claude Code) and **Codex (ChatGPT)** accounts at a glance — the 5‑hour session window and the weekly cap — with reset gifts, threshold alerts, and an optional floating widget.

<p align="center">
  <img alt="Quota AI popup" src="assets/screenshot-popup.png" width="380">
  &nbsp;
  <img alt="Quota AI floating widget" src="assets/screenshot-widget.png" width="300">
</p>

![platform](https://img.shields.io/badge/platform-macOS%2011%2B%20(Apple%20Silicon)-black)
![built with](https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%202-blue)
![license](https://img.shields.io/badge/license-MIT-green)

> Unofficial, local‑first tool. Not affiliated with Anthropic or OpenAI. See [Disclaimer](#disclaimer).

## Features

- **Both time windows** for every account: the **5‑hour session** and the **weekly** cap, plus per‑model weekly limits for Claude.
- **Activity‑ring gauges** with a **pace marker** — a tick showing how much of the cycle has elapsed, so you can tell when you are burning quota faster than the clock.
- **Multiple accounts**, Claude and Codex side by side.
- **Reset gifts**: shows Claude's free rate‑limit resets and lets you claim them (two‑tap confirm); shows Codex's auto‑applied reset credits.
- **Threshold alerts**: a macOS notification when a session hits 90% / 95% and when it resets.
- **Menu‑bar title**: full (`45% · 12%`) or compact (`C45 X81`) for notch Macs.
- **Floating widget**: a frosted, always‑on‑top mini window pinned to a corner.
- **Provider status dots**: live Anthropic / OpenAI incident status.
- **Status line export**: writes `~/.quota-ai/status.json` for tmux / Starship / your IDE.
- **30‑day history heatmap**, a global shortcut (`⌘⇧U`), and adjustable refresh interval.
- **Self‑updating** (see [Auto‑update](#auto-update)).

## Install

1. Download `QuotaAI-<version>.dmg` from the [latest release](https://github.com/bencode-vn/quota-ai/releases/latest).
2. Open the `.dmg` and drag **Quota AI** to Applications.
3. The app is signed with a self‑signed certificate (not notarized yet), so the first launch needs: **right‑click the app → Open → Open**.
4. Click the menu‑bar icon to open the popup. Add accounts from the **⚙ Settings** panel.

Requires **macOS 11+ on Apple Silicon**. (Intel build is planned.)

## How it works

Quota AI does not ask you for API keys. It reads the login sessions that the official CLIs already store on your Mac, **read‑only**:

- **Claude** — the token Claude Code keeps in the macOS Keychain, used to call Anthropic's usage endpoint.
- **Codex** — the token in `~/.codex/auth.json`, used to call ChatGPT's Codex usage endpoint.

It never refreshes those tokens (so it can't log the CLIs out) and never writes them anywhere. You can also sign in to an extra Claude account directly in the app via the standard OAuth flow in your browser.

## Privacy & Security

- **Runs 100% on your Mac.** There is **no server of ours**; nothing is sent to bencode.vn or any third party. No telemetry, no analytics, no ads.
- **Talks only to the official providers over HTTPS**: `claude.com` / `api.anthropic.com` and `chatgpt.com`. Each token is sent only to its own provider.
- **Tokens are read‑only** and never copied out or written to disk by the app. The app's own login tokens live in the **macOS Keychain**; the account list on disk holds only email, org name and percentages — no secrets.
- **OAuth** uses PKCE + a `state` check in your system browser; the app never sees your password.
- **Sandboxed web layer**: the UI is local only, under a strict Content‑Security‑Policy; the app runs with normal user privileges.

To remove everything: delete the app, delete the `ClaudeQuota` item in **Keychain Access**, and delete the data folder in `~/Library/Application Support`.

## Settings

Open the **⚙** panel in the popup:

- Add / sign in to accounts, open at login.
- Menu‑bar mode (full / compact), show used % or remaining %.
- Threshold alerts, global shortcut, floating widget, `status.json` export, refresh interval.
- 30‑day usage heatmap and "Check for updates".

## Auto‑update

The app checks a manifest on each launch and offers in‑app updates:

1. Endpoint: `https://github.com/bencode-vn/quota-ai/releases/latest/download/latest.json`.
2. Updates are signed with a minisign key; the app verifies them with the public key baked into the build, then installs and relaunches.
3. Because the app isn't notarized yet, macOS may ask you to approve the updated app the first time. Notarization (Apple Developer Program) is on the roadmap to make this seamless.

Maintainer release flow: `./build-mac.sh` then `./make-release.sh` (needs the private updater key), then upload `dist/*` to a new GitHub release.

## Build from source

```sh
# prerequisites: Rust (stable), Xcode command line tools
git clone https://github.com/bencode-vn/quota-ai.git
cd quota-ai

# (optional, once) create a stable self-signed cert so the Keychain
# "Always Allow" grant survives rebuilds:
./setup-signing.sh

# build, self-test, install to ~/Applications, and make a .dmg:
./build-mac.sh
```

`SKIP_SELFTEST=1` skips the self‑test; `NO_DMG=1` skips the disk image.

## Tech stack

Rust + [Tauri 2](https://tauri.app). Native‑TLS (works behind corporate proxies). No npm; the UI is plain HTML/CSS/JS. One codebase, Windows support planned.

## Disclaimer

This project relies on **internal, undocumented** endpoints of Claude Code and Codex. They can change or break at any time, and using them may be against the providers' terms of service. Use at your own risk. This is a personal tool, not affiliated with or endorsed by Anthropic or OpenAI.

## License

[MIT](LICENSE) © 2026 [bencode.vn](https://bencode.vn)

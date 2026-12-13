# <img src="assets/icon.svg" width="36" height="36" alt="" align="absmiddle"> PR Reviewer

Created in [T3 Code](https://t3.codes).

`prr` is a pull request reviewer for your browser. You start it from a terminal. It runs a small server on your own machine and opens the UI.

- Reviews GitHub and Bitbucket pull requests in one inbox.
- Bulk review: group look-alike PRs, review one, apply the verdict to the rest.
- Optional AI help through your own `claude` or `codex` CLI. AI never posts anything by itself.
- 11 themes. You can write your own.
- Local only. No account, no telemetry, no hosted service.

## Install

Linux (x86_64, aarch64) and macOS (Intel, Apple silicon):

```sh
curl -fsSL https://raw.githubusercontent.com/ianwijma/pr-reviewer/main/install.sh | sh
```

The script downloads the latest release, checks it against `SHA256SUMS` and puts `prr` in `~/.local/bin`. If that folder is not on your `PATH`, it adds one line to your shell startup file. Run it again to upgrade: it replaces the `prr` it installed before. Another program that is also called `prr` is left alone.

Pass flags after `sh -s --`:

```sh
curl -fsSL https://raw.githubusercontent.com/ianwijma/pr-reviewer/main/install.sh | sh -s -- --version 0.1.0
```

| Flag | Variable | Effect |
| --- | --- | --- |
| `--pre` | `PRR_PRE=1` | Install the newest release, pre-releases included. Uses the GitHub API; when rate limited it stops, set `GITHUB_TOKEN` then |
| `--version X.Y.Z` | `PRR_VERSION` | Install exactly this version |
| `--dir PATH` | `PRR_INSTALL_DIR` | Install into `PATH` (default: where this script put `prr` before, else `~/.local/bin`) |
| `--no-modify-path` | `PRR_NO_MODIFY_PATH=1` | Do not touch your shell startup file |
| `--force` | | Reinstall even when this version is already installed |
| `--dry-run` | | Print the download URL and stop |

Windows: use WSL for now. A native Windows build is planned as its own milestone.

### macOS

The macOS binaries are not code-signed. The install script downloads with `curl`, so Gatekeeper does not block them. After an update macOS may ask again for access to the keychain, because the binary changed.

## Update

| What | How |
| --- | --- |
| By hand | `prr update` (`--check` only looks, `--pre` also considers pre-releases) |
| Automatic check | On by default, at start. Turn off the **Check for updates** switch in Settings > Data |
| Notice in the UI | Install, Skip this version, or Later |

- Only full releases count. Pre-releases are ignored unless you install one on purpose.
- Before the binary is replaced, prr makes a backup of the database next to it (`prr-backup-<old version>.db`, the last 3 are kept).
- The download is checked against the release's `SHA256SUMS`.
- The check sends no token and no user data. It asks GitHub for the latest release, nothing else.

## First run

1. Run `prr`. Your browser opens on the local URL.
2. Connect a forge: `prr auth add github` or `prr auth add bitbucket` (or use the Connect screen).
3. Pick the repositories to watch. The inbox fills.
4. Optional: connect `claude` or `codex` under Settings. Run `prr doctor` if something is off.

## Commands

| Command | What it does |
| --- | --- |
| `prr` | Start the server and open the browser |
| `prr --no-open` | Start the server and print the URL |
| `prr stop` | Stop the running server |
| `prr auth add github` | Add a GitHub account |
| `prr auth add bitbucket` | Add a Bitbucket account (Atlassian email + API token) |
| `prr doctor` | Check your setup (tokens, git, AI CLIs, config dir) |
| `prr open <pr-url>` | Open a GitHub or Bitbucket PR in prr (starts or reuses the server) |
| `prr update` | Update to the latest release (`--check` only checks, `--pre` also considers pre-releases) |
| `prr theme check <file>...` | Check theme CSS files (contrast, states, hook coverage, hard rules) |

## Privacy and network

No telemetry. No crash reports. prr talks to these places only:

| Where | Why |
| --- | --- |
| The forges (`api.github.com` or your GitHub Enterprise URL, `api.bitbucket.org`) | Your PRs, with your token |
| Your git remotes (https or ssh) | Checkout for local review |
| Your own AI CLI (`claude`, `codex`) | Only when you start an AI run. The CLI uses its own login and network |
| `api.github.com` and `github.com` releases | Update check and download. No token, no user data. Off switch ("Check for updates") in Settings > Data |

Tokens live in the OS keychain. They never go to the browser, to the AI process or to logs. The server listens on `127.0.0.1` only. More in [SECURITY.md](SECURITY.md).

## Good to know

- **AI CLI terms.** The terms of Anthropic and OpenAI for scripted use of a personal subscription are unclear. prr runs your own CLI, with your own login, only when you start it. You carry that risk. Read the terms of your vendor.
- **Name clash.** Another tool, [`danobi/prr`](https://github.com/danobi/prr), uses the same command name (crates.io, Homebrew, Debian). If you have both, check which one is first on your `PATH`.
- **Logos.** The GitHub and Bitbucket logos are trademarks of their owners. They are not covered by the AGPL licence of this project.

## Themes

Themes are plain CSS files. Put yours in `~/.config/prr/themes/` (the file name is the theme name), press **Reload themes** and pick it in Settings > Appearance. The guide is [docs/designs/THEMING.md](docs/designs/THEMING.md). Check a file with `prr theme check my-theme.css`.

## Build from source and run

```sh
pnpm -C web install && pnpm -C web build
cargo build --release -p prr-cli
target/release/prr
```

`prr` starts a local server on `127.0.0.1` and opens the browser. Without `pnpm -C web build` the Rust crates still build and test, but the binary has no web UI. See [CONTRIBUTING.md](CONTRIBUTING.md) for the toolchains and checks.

### Dev and test environment variables

Not user features.

| Variable | Use |
| --- | --- |
| `PRR_CONFIG_DIR` | Config dir (database, lock, themes) instead of `~/.config/prr` |
| `PRR_GITHUB_API_URL` | GitHub API base URL, for example the `fake-github` test server |
| `PRR_SECRETS=file\|memory` | Keep tokens in a file or in memory instead of the OS keychain |
| `PRR_BITBUCKET_API_URL` | Bitbucket API base URL, for example a test server |
| `PRR_CLAUDE_BIN`, `PRR_CODEX_BIN` | Path of the `claude` or `codex` binary instead of the first one on `PATH` |
| `PRR_LIVE_GITHUB_TOKEN` | Enables the live fine-grained token checks in `prr doctor` |
| `PRR_RELEASES_API_URL` | Test only: the update check reads the latest release from this URL |

## Releases and licence

Releases are on [GitHub](https://github.com/ianwijma/pr-reviewer/releases). Notes live there, there is no CHANGELOG file. How a release is made: [docs/RELEASING.md](docs/RELEASING.md).

Licence: [AGPL-3.0](LICENSE). Third-party notices are in each release archive (`THIRD-PARTY-NOTICES`).

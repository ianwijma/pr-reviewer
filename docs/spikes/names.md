# Spike: names (M0)

Date: 2026-12-08. Decisions 9, 47. Plan section 5 "Packaging".

| id | question | answer | confidence |
|----|----------|--------|------------|
| N1 | Is `prr` free as a command? | **No.** `danobi/prr` (Rust, "mailing list style code reviews for GitHub", 413 stars, installs binary `prr`) is in crates.io, Homebrew core, and Debian/Ubuntu universe. Same domain as us. | verified by running |
| N1b | npm `prr` | Taken (unrelated, `Object.defineProperty` helper). Irrelevant: decision 47 has no npm package | verified by running |
| N1c | Arch / AUR | No `prr` in official repos or AUR | verified by running (APIs) |
| N2 | Crates `prr-core`, `prr-server`, `prr-cli`, `prr-github`, `prr-bitbucket`, `prr-forge` | All free on crates.io (404). Bare `prr` is taken (v0.21.0, 2025-10-04, 35k downloads) | verified by running |
| N3 | Free alternatives | `revu`, `prvw`, `prbulk`, `prsweep`, `prkit`, `batchr`, `prflow`, `prw`: free on crates.io, Homebrew formula and cask, Debian, Arch, AUR | verified by running |

**QUESTION:** `prr` clashes with a known same-domain CLI. Owner choice below.

## N1 Commands and results

- `cargo search prr --limit 20` -> first hit `prr = "0.21.0"`, same crate; no other crate is called `prr`.
- `curl https://crates.io/api/v1/crates/prr` -> 200: crate `prr` 0.21.0, "Mailing list style code reviews for github", repo https://github.com/danobi/prr, 28 versions, 35,586 downloads.
- `npm view prr` -> exists, 1.0.1, "A better Object.defineProperty()".
- `curl https://formulae.brew.sh/api/formula/prr.json` -> 200: homebrew/core, 0.21.0, GPL-2.0-or-later, homepage danobi/prr. Cask `prr` -> 404.
- `apt-cache policy prr` (this machine, Ubuntu): candidate `0.20.0-2`, package `prr` in `pool/universe/r/rust-prr`, same homepage.
- Arch: `archlinux.org/packages/search/json/?name=prr` -> 0 results; AUR RPC -> 0 results.
- GitHub: `danobi/prr` 413 stars. Other `prr` repos have 0-1 stars.
- PATH clash: `which prr` is empty here, but anyone with the Homebrew or apt package already has a different `/usr/bin/prr` or `/opt/homebrew/bin/prr`. Our install script would overwrite it or lose to PATH order, and the two tools are in the same space, so people will confuse them.

## N2 / N3 availability table (crates.io API, Homebrew formula and cask API, apt-cache, Arch API, AUR RPC)

| name | crates.io | Homebrew | Debian/Ubuntu | Arch/AUR |
|------|-----------|----------|---------------|----------|
| prr | taken | taken | taken | free |
| prr-core, prr-server, prr-cli, prr-github, prr-bitbucket, prr-forge | free | n/a | n/a | n/a |
| revu | free | free | free | free |
| prvw | free | free | free | free |
| prbulk | free | free | free | free |
| prsweep | free | free | free | free |
| prkit | free | free | free | free |
| batchr | free | free | free | free |
| prflow | free | free | free | free |
| prw | free | free | free | free |
| prq, prv, prx, rvw | taken on crates.io | free | free | `prx` in AUR |

Notes: `revu` is also on PyPI and npm (irrelevant to a Rust CLI, but a pip name clash). `prvw` has two small GitHub repos (a macOS Quick Look tool, 3 stars). Searches on GitHub found no well-known CLI named `revu`, `prw`, `prvw` or `prbulk`; trademark and web search not done.

## Options (owner choice, decision 47 / 9)

| option | command | crate names | pro | con |
|--------|---------|-------------|-----|-----|
| A. Rename everything | new name, e.g. `prbulk` or `prsweep` | `<name>`, `<name>-core`, ... | No clash anywhere, `cargo install` possible | Docs, mockups, decision 9 and 47 change |
| B. Keep `prr` command, publish under another crate name | `prr` (via `[[bin]] name`) | e.g. `prr-core` ... free, plus a free top-level crate | Keeps the name in docs | PATH clash with danobi/prr in Homebrew and apt; `cargo install` of both overwrite each other's `~/.cargo/bin/prr`; confusing |
| C. Keep `prr`, no crates.io | `prr` | none | Smallest change | Same PATH clash; plan already leans to install script + releases |

Recommendation: **A**, rename. Same domain as `danobi/prr` makes the name a permanent support problem, and Homebrew and Debian packaging later would be blocked by the name. Suggested name: `prsweep` (says bulk-reviewing PRs; free everywhere) or `prbulk` (literal). Short alternative: `prw`. The `prr-*` crate names are free but would only make sense under B.

Consequence for the plan: decisions 9 and 47 need an update once the owner chooses; all docs, mockups and `web`/crate names use `prr` today (search-and-replace later; no code depends on it yet).

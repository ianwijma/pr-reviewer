# M10 Hardening: notes

Spec: [m10-hardening.md](m10-hardening.md). Decisions 196-206.

## Block for plan.md section 6 (paste when M10 is marked done)
**M10 Hardening (decisions 196-206)**
Status: built on `t3/m10-release-hardening`, not merged.
- **Built, differs from the plan text above:** update check on by default at start, full releases only, off switch in Settings > Data ("Check for updates"); notice with Install / Skip this version / Later, then Restart now / Later (196). The restart keeps the tab: the new binary takes the same port, the session token goes over stdin. Own update code modelled on vpr, not the `self_update` crate; SHA256SUMS only, no signatures, no code signing (197, 198). DB backup `prr-backup-<old version>.db` (0600, last 3) before each binary replace. Release pipeline copied from vpr: manual dispatch with `version_bump`, `release_type`, `dry_run`; version 0.0.1 + minor + release gives v0.1.0 (199). `install.sh` like vpr (200). Linux musl + macOS, 4 targets (201). Theme matrix takes about 12 min, so CI runs it on PRs touching `web/**` or `docs/designs/themes/**` and nightly (202). `prr theme check` treats unknown hooks as warnings. Plan 4.9 Markdown: `skipHtml` without `rehype-raw` instead of `rehype-sanitize` (tests pin it).
- **Not verified:** a real release and a real self-update (no tags in this run; WP10 steps in the spec); musl build of `keyring` on CI (only `cargo check` locally); shellcheck and actionlint (not installed locally, run in CI); macOS keychain prompts after an unsigned update (risk 37).
- **Follow-ups:** file tree on the review screen is not virtualized (3,000 rows in the DOM, ready in 1.4 s); `LaterPage.tsx` dead code; "agent builds a theme from the guide" test run not done; matrix does not yet cover forced hover/focus, the Tasks tab, bulk-confirm/run and `/connect` without an account.

## Who copied what from vpr
| prr file | From `/home/ian/visualize-prs` |
| --- | --- |
| `.github/workflows/release.yml` | `.github/workflows/release.yml` (dispatch inputs, plan / version / package / release jobs, `release` environment, actor check) |
| `scripts/next-version.mjs`, `scripts/release/set-version.mjs`, `plan.sh`, `publish.sh`, `next-version.test.mjs` | same names (`--generate-notes`, pre-release from `-` in the version) |
| `install.sh` | `install.sh` (flags `--pre`, `--version`, `--dir`, `--no-modify-path`, PATH line, SHA-256 check) |
| `crates/cli/src/update.rs` | `src/update.rs` (start-up check with 6 h cache, pre-release rule, tar entry checks, `--version` sanity run, write next to binary then rename, unwritable-dir hint) |

## Open questions (not decided)
1. External contributor chip on bots: GitHub bots (Dependabot, Renovate) report `NONE`/`CONTRIBUTOR` and get the chip. Suggested: skip authors of type `Bot`.
2. Inbox chip label: the Author column is 88 px, so the chip reads `ext` with the full text in the tooltip. Suggested: keep `ext`.
3. Bitbucket avatars: the CSP allows only GitHub's avatar host, so Bitbucket avatars do not load (pre-existing). Allowing Atlassian's avatar CDN adds a network destination outside plan 4.9. Suggested: allow the Atlassian CDN, not Gravatar.

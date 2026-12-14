# Desktop notifications for new PRs

Decisions: `docs/decisions.md` #224, #225 (search that file for "notification"; do not read it whole).

## Goal
The local Rust server sends an OS desktop notification when a new PR arrives. Clicking it opens
`http://127.0.0.1:<port>/pr/<pr_key>` in the default browser. A setting picks the trigger.

## Setting
- New enum `NotifyMode { Off, ReviewRequests, AllNew }`, serde camelCase (`off`, `reviewRequests`, `allNew`),
  **default `ReviewRequests`** (lead's reading of #225; keep the default in one place, easy to change).
- Stored like the other settings: a `KEY_*` const + field in the store struct (`crates/core/src/settings.rs` ~:14-26, :226,
  `load` :267 with `get_or`), wire field in `Settings` (`crates/core/src/model.rs` ~:580, ts-rs),
  `to_wire` / `put_settings` in `crates/server/src/themes.rs`. Regenerate `web/src/generated/*.ts`; `scripts/check-types.sh` must pass.
- The setting only gates *sending*. Tracking (below) always runs, so switching it on or from review-only to all-new never floods.

## Detection (pure logic, `crates/server/src/notify.rs`, new)
`NotifyTracker`, in memory only, one per account (keyed by account id/forge), owned by the sync task.
Per account it keeps: `baselined: bool`, `watched_repos: HashSet<repo>`, `seen_prs: HashSet<pr_key>`,
`requested: HashSet<pr_key>` (PRs where `Section::ReviewRequested` was present), `notified: HashSet<pr_key>`.

`observe(prs: &[PrSummary], watched: &HashSet<repo>, viewer_login, mode) -> Vec<Candidate>` called after each
**successful** fetch of an account (sync.rs, after `db.replace_pr_cache` ~:607). A failed fetch does not call it.
1. First call for the account (`baselined == false`): record everything, return nothing. (No flood after start, and so no
   repeats across restarts: everything existing at start is baseline.)
2. A repo is *fresh* if it is in `watched` now but was not in the previous call's `watched`. PRs in fresh repos are recorded, never candidates.
   Repos outside the watched set (e.g. a GitHub review request in an unwatched repo) are never fresh.
3. Skip when `author.login` equals `viewer_login` (case-insensitive), when state is not open, or when `pr_key` is in `notified`.
4. `ReviewRequests`: candidate if `ReviewRequested` section present now and `pr_key` not in `requested` before.
   `AllNew`: candidate if `pr_key` not in `seen_prs` before, or the ReviewRequests rule matches. `Off`: none.
5. Update all sets (replace `requested` and `watched_repos` with the current ones; `seen_prs` and `notified` only grow,
   `seen_prs` may be pruned to keys present this cycle). Add returned keys to `notified`, so one PR notifies at most once per server run.
- Drafts are not filtered (note for the lead's report; easy to change).
- Find the watched-repo set the fetch already uses; if per-account isn't available, use the set passed to the adapter.

## Sending (end of `run_cycle`, before `SyncDone`)
- Gather candidates from all accounts in the cycle. If count <= 3: one notification each.
  Title `Review requested` or `New pull request`; body `<repo>#<number>: <title>` + ` by <author>`; url `<base>/pr/<pr_key>`
  (URL-encode the key the same way the web does, check `web/src/router.tsx:36` links).
- If count > 3: one summary, title `<N> new pull requests`, body lists up to 3 repo names, url `<base>/inbox`.
- Threshold `3` is a const.

## OS call behind a trait
```rust
pub struct DesktopNotification { pub title: String, pub body: String, pub url: String }
pub trait Notifier: Send + Sync { fn notify(&self, n: DesktopNotification); }
```
- `notify` must return immediately and never fail or panic. Tests use a `RecordingNotifier` (Mutex<Vec<_>>).
- `OsNotifier` (real): each call spawns a `std::thread` that does all OS work, so the sync loop never waits on D-Bus.
  - Crate: `notify-rust = "4"` (zbus backend, default features) in `crates/server`, plus the existing workspace `open = "5"`.
  - Linux/BSD: `Notification::new().appname("PR Reviewer").summary(..).body(..).action("default", "Open").show()`,
    then `handle.wait_for_action(|a| if a == "default" { open::that(url) })`. Returns on click, close or expiry.
  - macOS/Windows: `show()` only, no click handler (`#[cfg]`). Notification appears; clicking does not open the PR.
  - On error: `tracing::warn!` the first failure only (static `AtomicBool`), later failures at `debug!`. Same for `open::that` errors.
- `base_url` = `http://127.0.0.1:<port>` from the bound listener (`crates/server/src/lib.rs` ~:188, `AppState.port`).
  Build `Arc<dyn Notifier>` there and pass it into `sync::spawn`. Tests/other callers pass a no-op or recording notifier.

## What works where
| OS | Shown | Click opens PR |
|---|---|---|
| Linux (any freedesktop daemon) | yes | yes |
| macOS | yes (notify-rust, NSUserNotification) | no |
| Windows | yes (notify-rust, WinRT toast) | no |
| No daemon / headless | no, one warning logged, sync unaffected | - |

## Web
Review tab (`web/src/pages/settings/ReviewTab.tsx`): a "Desktop notifications" segmented radiogroup copying the one at :30.
Options: `Review requests` (default), `All new PRs`, `Off`. One short help line: "Sent by the app on this computer, also with the tab closed."
No other UI changes.

## Tests
- Unit tests in `notify.rs` for the tracker: baseline no-notify; new PR after baseline (AllNew) notifies; ReviewRequests ignores a
  plain new PR but catches a newly requested review on an existing PR; own PR skipped; no repeat next cycle; fresh repo baseline;
  unwatched repo review request still notifies; Off gives nothing but still tracks (switching to AllNew next cycle doesn't flood).
- Unit test for the sender: 3 candidates -> 3 notifications with `/pr/<key>` urls; 4 -> one summary with `/inbox`.
- `#[ignore]` test `real_os_notification` that sends one real notification through `OsNotifier` and sleeps a few seconds.
- Web: existing test pattern for the settings tab if one exists.

## Verify
`cargo test -p prr-server notify`, `cargo test -p prr-core settings`, `scripts/check-types.sh`, `pnpm -C web typecheck`,
`pnpm -C web test`. Full suite once at the end (CONTRIBUTING.md:30-32).

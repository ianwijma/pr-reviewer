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
`NotifyTracker`, in memory only, one per account (keyed by account id), owned by the sync task.
Core rule: **a source notifies only after it has been fetched successfully once before (its baseline)**. Being
listed as watched is not enough; the fetch that covers it must have succeeded in an earlier cycle.

Sources and their scope (decision #225: "every new PR in a watched repo"):
- **Watched repo** (`AllNew` only). A repo is baselined after the first cycle in which its PR list was fetched
  completely and successfully. Repos skipped by the Bitbucket per-cycle repo cap, or covered by a failed GitHub
  watched search (sync.rs ~:612), are not fetched that cycle: they do not baseline and their PRs do not notify.
- **Review-request feed** (both modes). Baselined after the first cycle in which the account's review-request data was
  fetched successfully (GitHub `review-requested:@me` search; Bitbucket reviewer rows).
- Anything else (watched people, other sections) is **never** a notification source. A PR that only arrives through a
  watched person, outside watched repos, never notifies as "new". This removes the flood when a person is newly watched.

Input per call: `observe(input: &Observation, viewer_login, mode) -> Vec<Candidate>` where
`Observation { prs: &[PrSummary], fetched_repos: HashSet<repo> /* lowercased, watched repos fully fetched OK this cycle */,
review_feed_ok: bool }`. Derive both from what the fetch code actually did (find the cap / partial-failure paths).
Called after each fetch of the account that wrote the PR cache; a fetch that fails as a whole does not call it.

State per account: `baselined_repos: HashSet<repo>`, `review_feed_baselined: bool`,
`seen_prs: HashMap<repo, HashSet<pr_key>>` (PRs seen in a successful fetch of that repo),
`requested: HashSet<pr_key>` (PRs with `Section::ReviewRequested` at the last successful review-feed fetch).

Rules per PR (skip own PRs: `author.login` == `viewer_login`, case-insensitive; skip non-open):
1. `AllNew` new-PR rule: repo is in `fetched_repos` AND was in `baselined_repos` before this call AND `pr_key` not in
   `seen_prs[repo]`.
2. Review rule (`ReviewRequests` and `AllNew`): `review_feed_ok` AND `review_feed_baselined` before this call AND
   `ReviewRequested` present now AND `pr_key` not in `requested`. This is a **state transition**: a review newly
   requested on a known PR notifies, and a re-request after removal notifies again (it left `requested`, then came back).
3. `Off`: no candidates. Tracking still runs.
4. One candidate per PR per cycle; if both rules hit, it is a review request.

Updates after the loop: `seen_prs[r]` = PRs of repo `r` this call, for each `r` in `fetched_repos` (repos not fetched
keep their old set); `baselined_repos ∪= fetched_repos`; if `review_feed_ok`: `requested` = PRs with the section now,
`review_feed_baselined = true` (if not ok, `requested` is left unchanged). There is no once-per-run `notified` set:
the transition rules are the dedupe. Nothing persists across restarts: everything open at start is baseline.
- Drafts are not filtered (undecided, leave as is).

## Mode on a settings error
`run_cycle` keeps the last successfully loaded `NotifyMode`. If loading settings fails it uses that; if none was ever
loaded it sends nothing this cycle (tracking still runs).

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
  - **Markup:** freedesktop servers parse the body as markup. On Linux/BSD escape `&`, `<`, `>` (and `"`, `'`) in the body
    (pure fn, unit-tested), so `a<b & c` shows as typed and `<a href=…>` in a PR title is plain text. The summary is plain text per the spec: do not escape it.
  - **Bounded waiters:** at most `MAX_WAITERS = 8` threads may wait for a click (AtomicUsize, decremented by a drop guard).
    Past the cap, show the notification without waiting (no click), `debug!` once. Each waiter ends after `WAIT_TIMEOUT = 30 min`:
    a timer closes that notification by id (D-Bus `CloseNotification` via notify-rust's API if it has one, else a direct zbus call),
    which makes `wait_for_action` return. If neither is possible, report `BLOCKED:` rather than leaving waiters unbounded in time.
  - **Panics:** the whole thread body runs in `catch_unwind`; a panic (notify-rust unwraps D-Bus replies) is reported like an error.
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
- One test per review fix: (1) a watched repo skipped in its first cycle (cap or failed search) does not fire its old PRs
  when first fetched; (2) waiter cap: past `MAX_WAITERS` no waiter is started (test the counter/guard logic, no daemon), panic
  in the body is caught; (3) markup escape of `a<b & c` and `<a href="x">`; (4) PRs from a newly watched person outside watched
  repos never notify in AllNew; (5) review removed then re-requested notifies again, and a failed review feed does not reset `requested`;
  (6) settings load error: keeps last mode, sends nothing when none known (test the mode-choosing helper).
- Unit test for the sender: 3 candidates -> 3 notifications with `/pr/<key>` urls; 4 -> one summary with `/inbox`.
- `#[ignore]` test `real_os_notification` that sends one real notification through `OsNotifier` and sleeps a few seconds.
- Web: existing test pattern for the settings tab if one exists.

## Verify
`cargo test -p prr-server notify`, `cargo test -p prr-core settings`, `scripts/check-types.sh`, `pnpm -C web typecheck`,
`pnpm -C web test`. Full suite once at the end (CONTRIBUTING.md:30-32).

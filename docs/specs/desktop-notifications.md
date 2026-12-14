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
review_feed_ok: bool, unfetched_repos: HashSet<repo> /* lowercased, watched repos skipped (cap) or failed this cycle */ }`.
Derive them from what the fetch code actually did (find the cap / partial-failure paths).
Called after each fetch of the account that wrote the PR cache; a fetch that fails as a whole does not call it.

State per account: `baselined_repos: HashSet<repo>`, `review_feed_baselined: bool`,
`ever_ready: HashMap<repo, HashSet<pr_key>>` (PRs seen non-draft in a successful fetch of that repo),
`requested: HashMap<pr_key, repo>` (PRs with `Section::ReviewRequested` at the last successful review-feed fetch),
`review_notified: HashSet<pr_key>` (PRs that got a review-request notification this run).

Rules per PR (skip own PRs: `author.login` == `viewer_login`, case-insensitive; skip non-open):
1. `AllNew` new-PR rule: PR is **not a draft** AND repo is in `fetched_repos` AND was in `baselined_repos` before this
   call AND `pr_key` not in `ever_ready[repo]` AND `pr_key` not in `review_notified`.
   Drafts (decision #227): a draft is silent in AllNew until it is marked ready; the first cycle it is seen ready it
   notifies once as `New pull request`. This also holds for a draft that already existed at baseline and is marked
   ready later: the ready event happened after the baseline, so it is news, not a flood. Ready -> draft -> ready does not
   repeat (`ever_ready` remembers). Already notified via a review request -> no second one. (The "ready notifies" part is
   the lead's reading: keep it one boolean const `NOTIFY_ON_READY = true`.)
2. Review rule (`ReviewRequests` and `AllNew`, drafts included): `review_feed_ok` AND `review_feed_baselined` before this
   call AND `ReviewRequested` present now AND `pr_key` not in `requested` AND NOT (repo in `fetched_repos` and repo not in
   `baselined_repos` before this call). The last clause: Bitbucket has no account-wide review feed, its review flag comes
   from each watched repo's own PR list (crates/bitbucket/src/inbox.rs:148), so the first successful fetch of a newly
   added / re-enabled / previously skipped repo records its review state silently as baseline. This is a **state
   transition**: a review newly requested on a known PR notifies, and a re-request after removal notifies again.
3. `Off`: no candidates. Tracking still runs.
4. One candidate per PR per cycle; if both rules hit, it is a review request. Add review hits to `review_notified`.

Updates after the loop: for each `r` in `fetched_repos`: `ever_ready[r]` = (old `ever_ready[r]` ∩ PRs of `r` now) ∪
non-draft PRs of `r` now (repos not fetched keep their old set); `baselined_repos ∪= fetched_repos`; if `review_feed_ok`:
`requested` = PRs with the section now, **plus** old entries whose repo is in `unfetched_repos` (their PRs are absent
only because the repo was skipped, so they must not re-fire next cycle); `review_feed_baselined = true`. If not ok,
`requested` is left unchanged. Prune `review_notified` to keys still present or in unfetched repos (cheap, optional).
**Unwatched repos are forgotten:** the watched set this call is `fetched_repos ∪ unfetched_repos` (a skipped or failed
repo is still watched and keeps its state). Remove every repo outside that set from `baselined_repos` and `ever_ready`,
so a repo disabled and later re-enabled baselines silently again (no "new PR" flood, no repeat Bitbucket review requests).
`requested` is not pruned by repo (GitHub review requests come from unwatched repos too); it is replaced each feed fetch.
Nothing persists across restarts: everything open at start is baseline.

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
  - **Markup:** freedesktop servers may parse the body as markup. On Linux/BSD escape only `&`, `<`, `>` in the body
    (pure fn, unit-tested), so `a<b & c` shows as typed and `<a href=…>` in a PR title is plain text. Do not escape `'` or `"`
    (daemons without markup would show `Don&apos;t`). In the notification thread ask the daemon's capabilities
    (`notify_rust::get_capabilities()`); if it does not list `body-markup`, do not escape at all. If the call fails, escape.
    The summary is plain text: never escape it.
  - **Bounded waiters, hard deadline:** at most `MAX_WAITERS = 8` threads may wait for a click (AtomicUsize, drop guard).
    Past the cap, show the notification without a click action, `debug!` once. Every waiter **returns and frees its slot
    within `WAIT_TIMEOUT = 30 min` whatever the daemon does** (also when the daemon restarted and never sends a closed signal).
    Preferred: replace `wait_for_action` with an own wait: subscribe to `ActionInvoked` and `NotificationClosed` on the
    session bus with zbus **before** `show()`, then wait for a signal with our id under a deadline (e.g. a current-thread
    tokio runtime + `tokio::time::timeout`, or zbus/async-io timers). On timeout send `CloseNotification` best-effort and
    return. Fallback if that is not workable: run `wait_for_action` in an inner thread and have the slot holder wait on a
    channel with the deadline, freeing the slot on timeout (the inner thread is abandoned; state this in a comment).
  - **One connection for send and listen:** GNOME Shell delivers `ActionInvoked` / `NotificationClosed` only to the D-Bus
    connection that sent the notification. So the waiter opens one zbus session connection, adds the match rules on it,
    then sends `org.freedesktop.Notifications.Notify` (app_name, replaces_id 0, app_icon "", summary, body,
    actions `["default", "Open"]`, hints {}, expire_timeout -1) **on that same connection**, takes the returned id, and
    waits on that connection's stream. notify-rust's `show()` is no longer used on the click path (keep it for the
    cap-exceeded no-click path and non-Linux). Subscribe-before-send, id filter, hard deadline and slot release stay.
  - **Sender filter:** the match rules also set `sender("org.freedesktop.Notifications")`, and the stream filter checks
    that the message's sender is the unique name owning `org.freedesktop.Notifications` (resolve with
    `GetNameOwner` once after subscribing), so only the notification service's signals count.
  - **Order on the Linux thread (round 4):** open the session connection; call `GetCapabilities` on it (a method call
    auto-starts an installed but stopped daemon, so this is the explicit start; its result drives markup escaping and
    the actions check); then `GetNameOwner`, match rules, `Notify`, wait. If capabilities lack `actions`: send a plain
    notification (no action, no slot, no wait) and return. The waiter slot is taken only for the clickable path.
  - **Every D-Bus call has a timeout (round 4):** connect, `GetCapabilities`, `GetNameOwner`, add-match, `Notify`,
    `CloseNotification` and any notify-rust `show()` fallback each run under a short timeout (`DBUS_CALL_TIMEOUT = 5 s`);
    blocking notify-rust calls run on a helper thread joined with that timeout (or are replaced by zbus calls on the
    same connection). So `WAIT_TIMEOUT` plus a few seconds is the true upper bound and the slot is always freed.
  - **Non-Linux build:** every item used only by Linux code (statics, consts, helpers, imports) carries the same `cfg`,
    so `clippy -D warnings` passes on macOS and Windows targets.
  - **Outcome:** the Linux show function returns an outcome enum (`Clicked(url opened ok?)`, `ClosedWithoutClick`,
    `TimedOut`, `Failed`) and takes the wait timeout as a parameter (`WAIT_TIMEOUT` in production). `OsNotifier::notify`
    ignores the outcome. Used by the manual click check below.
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
- Round 2: (a) a newly added Bitbucket repo whose first fetch shows old PRs with `ReviewRequested` notifies nothing, and a
  review newly requested there next cycle does notify; same for a repo skipped by the cap in its first cycles; (b) a
  baselined repo skipped one cycle and fetched the next does not re-fire its review requests; (c) waiter returns by the
  deadline when no signal ever arrives (test the wait helper with a short timeout and a never-firing signal source, no
  daemon); (d) escape keeps `'` and `"`, and no escaping when capabilities lack `body-markup` (test the pure decision fn);
  (e) drafts: silent in AllNew; draft with review request notifies (both modes); draft marked ready notifies once
  (and not again after ready -> draft -> ready); draft that existed at baseline and is marked ready later notifies once;
  draft that already notified via review request does not notify again when marked ready.
- Round 3: (a) repo unwatched then re-watched: its PRs opened meanwhile do not notify in AllNew and its old Bitbucket
  review requests do not re-fire; a repo only skipped/failed for a cycle keeps its baseline (no re-baseline, new PRs
  after it comes back still notify); (b) sender filter: a signal with our id from another sender is ignored (test the
  pure filter / `wait_for_signal` with a fake stream carrying a sender field).
- **Manual click check** (`#[ignore]`, `manual_click_check` in notify.rs tests): sends one real notification through the
  production Linux path with url `https://example.com/`, timeout 5 min, then prints exactly one line:
  `CLICK RECEIVED, opened https://example.com/`, `CLOSED WITHOUT CLICK`, or `TIMEOUT` (or `FAILED: <reason>`).
  Run: `cargo test -p prr-server --lib manual_click_check -- --ignored --nocapture`.
- Unit test for the sender: 3 candidates -> 3 notifications with `/pr/<key>` urls; 4 -> one summary with `/inbox`.
- `#[ignore]` test `real_os_notification` that sends one real notification through `OsNotifier` and sleeps a few seconds.
- Web: existing test pattern for the settings tab if one exists.

## Verify
`cargo test -p prr-server notify`, `cargo test -p prr-core settings`, `scripts/check-types.sh`, `pnpm -C web typecheck`,
`pnpm -C web test`. Full suite once at the end (CONTRIBUTING.md:30-32).

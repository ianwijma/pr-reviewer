//! Desktop notifications for new PRs (decisions 224, 225).
//!
//! [`NotifyTracker`] decides, per account and in memory only, which PRs of a successful fetch
//! deserve a notification. [`send`] turns the candidates of a cycle into notifications, and a
//! [`Notifier`] shows them. The setting only gates sending: tracking always runs, so switching
//! the mode on never floods.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use prr_core::model::{NotifyMode, PrState, PrSummary, Section};

/// More candidates than this in one cycle become a single summary notification.
pub const SUMMARY_THRESHOLD: usize = 3;

/// A PR the tracker wants a notification for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub pr_key: String,
    /// `owner/name`.
    pub repo: String,
    pub number: u32,
    pub title: String,
    pub author: String,
    /// The viewer's review is requested (title `Review requested`), else just a new PR.
    pub review_requested: bool,
}

/// What one successful fetch of an account covered.
#[derive(Debug)]
pub struct Observation<'a> {
    pub prs: &'a [PrSummary],
    /// Lowercased `owner/name` of the watched repos whose PR list was fetched completely and
    /// successfully this cycle (not skipped by a cap, not in a failed search).
    pub fetched_repos: HashSet<String>,
    /// The account's review-request data was fetched successfully this cycle.
    pub review_feed_ok: bool,
}

/// What one account has shown so far in this server run. A source notifies only after an earlier
/// successful fetch of it (its baseline). Only watched repos and the review-request feed are
/// sources: a PR that arrives only through a watched person never notifies as new.
#[derive(Debug, Default)]
pub struct NotifyTracker {
    /// Lowercased watched repos that were fetched completely in an earlier call.
    baselined_repos: HashSet<String>,
    review_feed_baselined: bool,
    /// Per lowercased repo: PR keys seen in a successful fetch of that repo.
    seen_prs: HashMap<String, HashSet<String>>,
    /// PRs with the review-requested section at the last successful review-feed fetch.
    requested: HashSet<String>,
}

impl NotifyTracker {
    /// Call after each fetch of the account that wrote the PR cache. `viewer_login` is skipped as
    /// author. Tracking always runs; `Off` only returns nothing.
    pub fn observe(
        &mut self,
        input: &Observation<'_>,
        viewer_login: &str,
        mode: NotifyMode,
    ) -> Vec<Candidate> {
        let mut out = Vec::new();
        let mut requested_now = HashSet::new();
        for pr in input.prs {
            let repo = pr.repo.to_lowercase();
            let is_requested = pr.sections.contains(&Section::ReviewRequested);
            if is_requested {
                requested_now.insert(pr.pr_key.clone());
            }
            if mode == NotifyMode::Off
                || pr.author.login.eq_ignore_ascii_case(viewer_login)
                || pr.state != PrState::Open
            {
                continue;
            }
            let review_hit = input.review_feed_ok
                && self.review_feed_baselined
                && is_requested
                && !self.requested.contains(&pr.pr_key);
            let new_hit = mode == NotifyMode::AllNew
                && input.fetched_repos.contains(&repo)
                && self.baselined_repos.contains(&repo)
                && !self
                    .seen_prs
                    .get(&repo)
                    .is_some_and(|s| s.contains(&pr.pr_key));
            if review_hit || new_hit {
                out.push(Candidate {
                    pr_key: pr.pr_key.clone(),
                    repo: pr.repo.clone(),
                    number: pr.pr_ref.number,
                    title: pr.title.clone(),
                    author: pr.author.login.clone(),
                    review_requested: review_hit,
                });
            }
        }
        for repo in &input.fetched_repos {
            let keys = input
                .prs
                .iter()
                .filter(|p| p.repo.eq_ignore_ascii_case(repo))
                .map(|p| p.pr_key.clone())
                .collect();
            self.seen_prs.insert(repo.clone(), keys);
        }
        self.baselined_repos
            .extend(input.fetched_repos.iter().cloned());
        if input.review_feed_ok {
            self.requested = requested_now;
            self.review_feed_baselined = true;
        }
        out
    }
}

/// The mode to send with this cycle: the freshly loaded one, else the last one that loaded.
/// `None` (never loaded, load failed) sends nothing. `last` is updated on success.
pub fn choose_mode<E>(
    loaded: Result<NotifyMode, E>,
    last: &mut Option<NotifyMode>,
) -> Option<NotifyMode> {
    if let Ok(m) = loaded {
        *last = Some(m);
    }
    *last
}

/// What the OS shows. `url` opens in the default browser when the notification is clicked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopNotification {
    pub title: String,
    pub body: String,
    pub url: String,
}

/// Shows a notification. Must return at once and never fail or panic.
pub trait Notifier: Send + Sync {
    fn notify(&self, n: DesktopNotification);
}

/// Shows nothing.
pub struct NoopNotifier;

impl Notifier for NoopNotifier {
    fn notify(&self, _n: DesktopNotification) {}
}

/// Keeps what it is given, for tests.
#[derive(Default)]
pub struct RecordingNotifier(pub Mutex<Vec<DesktopNotification>>);

impl RecordingNotifier {
    pub fn taken(&self) -> Vec<DesktopNotification> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Notifier for RecordingNotifier {
    fn notify(&self, n: DesktopNotification) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(n);
    }
}

/// Same escaping as the web's `encodeURIComponent`, so the link matches the router's `/pr/$key`.
fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Turn the candidates of one cycle into notifications: one each, or one summary past
/// [`SUMMARY_THRESHOLD`]. `base_url` is `http://127.0.0.1:<port>`.
pub fn send(notifier: &dyn Notifier, base_url: &str, candidates: &[Candidate]) {
    if candidates.is_empty() {
        return;
    }
    if candidates.len() > SUMMARY_THRESHOLD {
        let mut repos: Vec<&str> = Vec::new();
        for c in candidates {
            if !repos.contains(&c.repo.as_str()) {
                repos.push(&c.repo);
            }
        }
        let mut body = repos.iter().take(3).copied().collect::<Vec<_>>().join(", ");
        if repos.len() > 3 {
            body.push_str(", ...");
        }
        notifier.notify(DesktopNotification {
            title: format!("{} new pull requests", candidates.len()),
            body,
            url: format!("{base_url}/inbox"),
        });
        return;
    }
    for c in candidates {
        notifier.notify(DesktopNotification {
            title: if c.review_requested {
                "Review requested"
            } else {
                "New pull request"
            }
            .to_owned(),
            body: format!("{}#{}: {} by {}", c.repo, c.number, c.title, c.author),
            url: format!("{base_url}/pr/{}", encode_component(&c.pr_key)),
        });
    }
}

/// The real notifier: every call runs on its own thread, so the sync loop never waits on D-Bus.
pub struct OsNotifier;

/// Only the first OS failure is a warning; the rest would repeat every cycle.
static WARNED: AtomicBool = AtomicBool::new(false);

fn report(what: &str, e: &dyn std::fmt::Display) {
    if WARNED.swap(true, Ordering::Relaxed) {
        tracing::debug!("desktop notification: {what}: {e}");
    } else {
        tracing::warn!(
            "desktop notification: {what}: {e} (further failures are logged at debug level)"
        );
    }
}

/// At most this many threads wait for a click at the same time.
pub const MAX_WAITERS: usize = 8;
/// A waiter gives up after this long and closes its notification.
pub const WAIT_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Counts the threads waiting for a click.
#[derive(Debug, Default)]
pub struct Waiters(AtomicUsize);

/// Holds one waiter slot; the slot is free again when it drops.
#[derive(Debug)]
pub struct WaiterGuard<'a>(&'a AtomicUsize);

impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Waiters {
    pub const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }

    /// A slot, or `None` when `cap` threads already wait.
    pub fn try_acquire(&self, cap: usize) -> Option<WaiterGuard<'_>> {
        self.0
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < cap).then_some(n + 1)
            })
            .ok()
            .map(|_| WaiterGuard(&self.0))
    }
}

static WAITERS: Waiters = Waiters::new();
/// The "no waiter slot left" note is logged once.
static CAP_LOGGED: AtomicBool = AtomicBool::new(false);

/// Runs `f`; a panic (notify-rust unwraps D-Bus replies) is reported like an error.
fn guarded(f: impl FnOnce() + std::panic::UnwindSafe) {
    if let Err(p) = std::panic::catch_unwind(f) {
        let msg = p
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| p.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".to_owned());
        report("panicked", &msg);
    }
}

/// Freedesktop servers parse the body as markup: `a<b & c` must show as typed. The summary is
/// plain text and is not escaped.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn escape_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

impl Notifier for OsNotifier {
    fn notify(&self, n: DesktopNotification) {
        let spawned = std::thread::Builder::new()
            .name("prr-notify".into())
            .spawn(move || guarded(move || show(&n)));
        if let Err(e) = spawned {
            report("cannot start thread", &e);
        }
    }
}

/// Closes notification `id` on the freedesktop server, which ends `wait_for_action`.
#[cfg(all(unix, not(target_os = "macos")))]
fn close_by_id(id: u32) {
    let res = zbus::block_on(async {
        let conn = zbus::Connection::session().await?;
        conn.call_method(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            Some("org.freedesktop.Notifications"),
            "CloseNotification",
            &(id,),
        )
        .await
        .map(|_| ())
    });
    if let Err(e) = res {
        report("cannot close", &e);
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn show(n: &DesktopNotification) {
    let mut note = notify_rust::Notification::new();
    note.appname("PR Reviewer")
        .summary(&n.title)
        .body(&escape_markup(&n.body));
    let Some(slot) = WAITERS.try_acquire(MAX_WAITERS) else {
        if !CAP_LOGGED.swap(true, Ordering::Relaxed) {
            tracing::debug!("desktop notification: too many waiting, shown without a click action");
        }
        if let Err(e) = note.show() {
            report("cannot show", &e);
        }
        return;
    };
    note.action("default", "Open");
    let handle = match note.show() {
        Ok(h) => h,
        Err(e) => {
            report("cannot show", &e);
            return;
        }
    };
    let id = handle.id();
    // Dropping `done` (when the wait ends) stops the timer early.
    let (done, timer) = std::sync::mpsc::channel::<()>();
    let timer_thread = std::thread::Builder::new()
        .name("prr-notify-timer".into())
        .spawn(move || {
            if timer.recv_timeout(WAIT_TIMEOUT) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                guarded(|| close_by_id(id));
            }
        });
    if let Err(e) = timer_thread {
        // No timer, no unbounded wait: leave the notification without a click action.
        report("cannot start thread", &e);
        return;
    }
    // Returns on click, close or expiry.
    handle.wait_for_action(|action| {
        if action == "default"
            && let Err(e) = open::that(&n.url)
        {
            report("cannot open the browser", &e);
        }
    });
    drop(done);
    drop(slot);
}

// macOS and Windows: the toast shows, a click does not open the PR.
#[cfg(not(all(unix, not(target_os = "macos"))))]
fn show(n: &DesktopNotification) {
    let mut note = notify_rust::Notification::new();
    note.appname("PR Reviewer").summary(&n.title).body(&n.body);
    if let Err(e) = note.show() {
        report("cannot show", &e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prr_core::model::{Author, CiState, Forge, MyState, PrRef, ReviewDecision};

    const ME: &str = "me";

    fn pr(number: u32, repo: &str, author: &str, sections: Vec<Section>) -> PrSummary {
        let (owner, name) = repo.split_once('/').unwrap();
        let pr_ref = PrRef {
            forge: Forge::Github,
            host: "github.com".into(),
            owner: owner.into(),
            repo: name.into(),
            number,
        };
        let ts: jiff::Timestamp = "2026-12-01T10:00:00Z".parse().unwrap();
        PrSummary {
            pr_key: pr_ref.pr_key(),
            pr_ref,
            id: format!("id{number}"),
            url: String::new(),
            repo: repo.into(),
            title: format!("Title {number}"),
            author: Author {
                login: author.into(),
                avatar_url: None,
                is_bot: false,
                display_name: None,
                id: None,
            },
            state: PrState::Open,
            draft: false,
            created_at: ts,
            updated_at: ts,
            head_sha: "h".into(),
            base_sha: "b".into(),
            additions: 1,
            deletions: 1,
            files_count: 1,
            comments_count: 0,
            ci_state: CiState::None,
            review_decision: ReviewDecision::None,
            my_state: MyState::New,
            labels: vec![],
            sections,
            watched_by: vec![],
            local_tags: vec![],
            done_until_sha: None,
            snoozed_until: None,
            snooze_until_update_at: None,
            risk: None,
            paths: None,
            first_time_author: None,
            external_contributor: false,
            lockfile_lines: None,
            reviewed_head: None,
            reviewed_read_for: None,
            clusters: vec![],
        }
    }

    fn watched(repos: &[&str]) -> HashSet<String> {
        repos.iter().map(|r| (*r).to_owned()).collect()
    }

    fn keys(c: &[Candidate]) -> Vec<u32> {
        c.iter().map(|c| c.number).collect()
    }

    /// A fully successful fetch: every watched repo fetched, review feed ok.
    fn ok<'a>(prs: &'a [PrSummary], w: &HashSet<String>) -> Observation<'a> {
        Observation {
            prs,
            fetched_repos: w.clone(),
            review_feed_ok: true,
        }
    }

    /// A tracker that already did its baseline call over `prs`.
    fn baselined(prs: &[PrSummary], w: &HashSet<String>, mode: NotifyMode) -> NotifyTracker {
        let mut t = NotifyTracker::default();
        assert!(t.observe(&ok(prs, w), ME, mode).is_empty());
        t
    }

    #[test]
    fn the_first_call_is_baseline() {
        let w = watched(&["o/r"]);
        let mut t = NotifyTracker::default();
        let prs = [pr(1, "o/r", "bob", vec![Section::ReviewRequested])];
        assert!(t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew).is_empty());
    }

    #[test]
    fn all_new_notifies_for_a_new_pr_once() {
        let w = watched(&["o/r"]);
        let mut prs = vec![pr(1, "o/r", "bob", vec![])];
        let mut t = baselined(&prs, &w, NotifyMode::AllNew);
        prs.push(pr(2, "o/r", "bob", vec![]));
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew)), [2]);
        // No repeat next cycle.
        assert!(t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew).is_empty());
    }

    #[test]
    fn review_requests_ignore_a_plain_new_pr_but_catch_a_new_request() {
        let w = watched(&["o/r"]);
        let mut prs = vec![pr(1, "o/r", "bob", vec![])];
        let mut t = baselined(&prs, &w, NotifyMode::ReviewRequests);
        prs.push(pr(2, "o/r", "bob", vec![]));
        let m = NotifyMode::ReviewRequests;
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
        // The review of the existing PR 1 gets requested.
        prs[0].sections = vec![Section::ReviewRequested];
        let c = t.observe(&ok(&prs, &w), ME, m);
        assert_eq!(keys(&c), [1]);
        assert!(c[0].review_requested);
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
    }

    #[test]
    fn own_and_closed_prs_are_skipped() {
        let w = watched(&["o/r"]);
        let mut t = baselined(&[], &w, NotifyMode::AllNew);
        let mut closed = pr(2, "o/r", "bob", vec![]);
        closed.state = PrState::Merged;
        let prs = [pr(1, "o/r", "ME", vec![]), closed];
        assert!(t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew).is_empty());
    }

    #[test]
    fn a_fresh_repo_is_baseline() {
        let mut t = baselined(&[], &watched(&["o/r"]), NotifyMode::AllNew);
        let prs = [pr(1, "o/new", "bob", vec![]), pr(2, "o/r", "bob", vec![])];
        let w = watched(&["o/r", "o/new"]);
        // `o/new` is fetched for the first time in this call: its PRs are not news. `o/r` is.
        let c = t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew);
        assert_eq!(keys(&c), [2]);
        // Later PRs of the new repo do notify.
        let prs = [
            pr(1, "o/new", "bob", vec![]),
            pr(2, "o/r", "bob", vec![]),
            pr(3, "o/new", "bob", vec![]),
        ];
        let c = t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew);
        assert_eq!(keys(&c), [3]);
    }

    #[test]
    fn a_review_request_in_an_unwatched_repo_still_notifies() {
        let w = watched(&["o/r"]);
        let mut t = baselined(&[], &w, NotifyMode::ReviewRequests);
        let prs = [pr(1, "other/x", "bob", vec![Section::ReviewRequested])];
        assert_eq!(
            keys(&t.observe(&ok(&prs, &w), ME, NotifyMode::ReviewRequests)),
            [1]
        );
    }

    #[test]
    fn off_gives_nothing_but_still_tracks() {
        let w = watched(&["o/r"]);
        let mut prs = vec![pr(1, "o/r", "bob", vec![])];
        let mut t = baselined(&prs, &w, NotifyMode::Off);
        prs.push(pr(2, "o/r", "bob", vec![Section::ReviewRequested]));
        assert!(t.observe(&ok(&prs, &w), ME, NotifyMode::Off).is_empty());
        // Switching to all-new next cycle does not flood with what Off already saw.
        assert!(t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew).is_empty());
        prs.push(pr(3, "o/r", "bob", vec![]));
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew)), [3]);
    }

    #[test]
    fn a_repo_skipped_in_its_first_cycle_does_not_fire_old_prs_later() {
        let w = watched(&["o/r", "o/late"]);
        let mut t = NotifyTracker::default();
        let prs = [pr(1, "o/r", "bob", vec![])];
        // `o/late` was skipped (cap or failed search): not fetched, no baseline.
        let first = Observation {
            prs: &prs,
            fetched_repos: watched(&["o/r"]),
            review_feed_ok: true,
        };
        assert!(t.observe(&first, ME, NotifyMode::AllNew).is_empty());
        // Next cycle it is fetched for the first time: its old PR is baseline, not news.
        let prs = [pr(1, "o/r", "bob", vec![]), pr(7, "o/late", "bob", vec![])];
        assert!(t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew).is_empty());
        // Only now a new PR of it notifies.
        let prs = [
            pr(1, "o/r", "bob", vec![]),
            pr(7, "o/late", "bob", vec![]),
            pr(8, "o/late", "bob", vec![]),
        ];
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew)), [8]);
    }

    #[test]
    fn a_pr_of_a_newly_watched_person_outside_watched_repos_never_notifies() {
        let w = watched(&["o/r"]);
        let mut t = baselined(&[], &w, NotifyMode::AllNew);
        let mut theirs = pr(1, "other/x", "carol", vec![Section::WatchedAuthor]);
        theirs.watched_by = vec![];
        let prs = [theirs];
        assert!(t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew).is_empty());
        assert!(t.observe(&ok(&prs, &w), ME, NotifyMode::AllNew).is_empty());
    }

    #[test]
    fn a_re_request_after_removal_notifies_again_and_a_failed_feed_keeps_state() {
        let w = watched(&["o/r"]);
        let m = NotifyMode::ReviewRequests;
        let mut prs = vec![pr(1, "o/r", "bob", vec![])];
        let mut t = baselined(&prs, &w, m);
        prs[0].sections = vec![Section::ReviewRequested];
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, m)), [1]);
        // The feed fails: the PR shows without the section, `requested` stays.
        fn failed(prs: &[PrSummary]) -> Observation<'_> {
            Observation {
                prs,
                fetched_repos: HashSet::new(),
                review_feed_ok: false,
            }
        }
        let plain = [pr(1, "o/r", "bob", vec![])];
        assert!(t.observe(&failed(&plain), ME, m).is_empty());
        // Back with the request: still the same request, no repeat.
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
        // Removed (feed ok), then requested again: notifies.
        assert!(t.observe(&ok(&plain, &w), ME, m).is_empty());
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, m)), [1]);
    }

    #[test]
    fn a_settings_error_keeps_the_last_mode_or_sends_nothing() {
        let mut last = None;
        let err: Result<NotifyMode, &str> = Err("db");
        assert_eq!(choose_mode(err, &mut last), None);
        assert_eq!(
            choose_mode(Ok::<_, &str>(NotifyMode::AllNew), &mut last),
            Some(NotifyMode::AllNew)
        );
        assert_eq!(choose_mode(Err("db"), &mut last), Some(NotifyMode::AllNew));
        assert_eq!(
            choose_mode(Ok::<_, &str>(NotifyMode::Off), &mut last),
            Some(NotifyMode::Off)
        );
    }

    #[test]
    fn waiters_are_capped_and_freed_by_the_guard() {
        let w = Waiters::new();
        let guards: Vec<_> = (0..MAX_WAITERS)
            .map(|_| w.try_acquire(MAX_WAITERS).expect("slot"))
            .collect();
        assert!(w.try_acquire(MAX_WAITERS).is_none());
        drop(guards);
        assert!(w.try_acquire(MAX_WAITERS).is_some());
    }

    #[test]
    fn a_panic_in_the_thread_body_is_caught() {
        guarded(|| panic!("zbus unwrap"));
    }

    #[test]
    fn markup_in_the_body_is_escaped() {
        assert_eq!(escape_markup("a<b & c"), "a&lt;b &amp; c");
        assert_eq!(
            escape_markup(r#"<a href="x">"#),
            "&lt;a href=&quot;x&quot;&gt;"
        );
        assert_eq!(escape_markup("it's"), "it&apos;s");
    }

    fn cand(n: u32) -> Candidate {
        Candidate {
            pr_key: format!("github:github.com/o/r#{n}"),
            repo: format!("o/r{n}"),
            number: n,
            title: format!("T{n}"),
            author: "bob".into(),
            review_requested: n == 1,
        }
    }

    #[test]
    fn up_to_three_candidates_are_one_notification_each() {
        let rec = RecordingNotifier::default();
        send(&rec, "http://127.0.0.1:1234", &[cand(1), cand(2), cand(3)]);
        let got = rec.taken();
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].title, "Review requested");
        assert_eq!(got[1].title, "New pull request");
        assert_eq!(got[0].body, "o/r1#1: T1 by bob");
        assert_eq!(
            got[0].url,
            "http://127.0.0.1:1234/pr/github%3Agithub.com%2Fo%2Fr%231"
        );
    }

    #[test]
    fn more_than_three_candidates_are_one_summary() {
        let rec = RecordingNotifier::default();
        send(
            &rec,
            "http://127.0.0.1:1234",
            &[cand(1), cand(2), cand(3), cand(4)],
        );
        let got = rec.taken();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].title, "4 new pull requests");
        assert_eq!(got[0].body, "o/r1, o/r2, o/r3, ...");
        assert_eq!(got[0].url, "http://127.0.0.1:1234/inbox");
    }

    /// Sends one real notification; needs a desktop session. Run by hand:
    /// `cargo test -p prr-server real_os_notification -- --ignored --nocapture`
    #[test]
    #[ignore = "shows a real desktop notification"]
    fn real_os_notification() {
        OsNotifier.notify(DesktopNotification {
            title: "PR Reviewer".into(),
            body: "Test notification. Click to open the inbox.".into(),
            url: "http://127.0.0.1:1/inbox".into(),
        });
        std::thread::sleep(std::time::Duration::from_secs(5));
        assert!(
            !WARNED.load(Ordering::Relaxed),
            "the OS notification failed (see the warning above)"
        );
    }
}

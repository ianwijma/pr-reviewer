//! Desktop notifications for new PRs (decisions 224, 225).
//!
//! [`NotifyTracker`] decides, per account and in memory only, which PRs of a successful fetch
//! deserve a notification. [`send`] turns the candidates of a cycle into notifications, and a
//! [`Notifier`] shows them. The setting only gates sending: tracking always runs, so switching
//! the mode on never floods.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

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

/// What one account has shown so far in this server run.
#[derive(Debug, Default)]
pub struct NotifyTracker {
    baselined: bool,
    /// Lowercased `owner/name` of the watched repos at the previous call.
    watched_repos: HashSet<String>,
    seen_prs: HashSet<String>,
    /// PRs that had the review-requested section at the previous call.
    requested: HashSet<String>,
    notified: HashSet<String>,
}

impl NotifyTracker {
    /// Call after each successful fetch of the account. `watched` holds the lowercased `owner/name`
    /// of the enabled watched repos. Returns the PRs to notify for, at most once each per run.
    pub fn observe(
        &mut self,
        prs: &[PrSummary],
        watched: &HashSet<String>,
        viewer_login: &str,
        mode: NotifyMode,
    ) -> Vec<Candidate> {
        let first = !self.baselined;
        // A repo that just became watched: its PRs are baseline, not news.
        let fresh: HashSet<&String> = watched.difference(&self.watched_repos).collect();
        let mut out = Vec::new();
        let mut requested_now = HashSet::new();
        for pr in prs {
            let is_requested = pr.sections.contains(&Section::ReviewRequested);
            if is_requested {
                requested_now.insert(pr.pr_key.clone());
            }
            if first
                || fresh.contains(&pr.repo.to_lowercase())
                || pr.author.login.eq_ignore_ascii_case(viewer_login)
                || pr.state != PrState::Open
                || self.notified.contains(&pr.pr_key)
            {
                continue;
            }
            let newly_requested = is_requested && !self.requested.contains(&pr.pr_key);
            let is_new = !self.seen_prs.contains(&pr.pr_key);
            let hit = match mode {
                NotifyMode::Off => false,
                NotifyMode::ReviewRequests => newly_requested,
                NotifyMode::AllNew => is_new || newly_requested,
            };
            if hit {
                out.push(Candidate {
                    pr_key: pr.pr_key.clone(),
                    repo: pr.repo.clone(),
                    number: pr.pr_ref.number,
                    title: pr.title.clone(),
                    author: pr.author.login.clone(),
                    review_requested: is_requested,
                });
            }
        }
        self.baselined = true;
        self.watched_repos.clone_from(watched);
        self.requested = requested_now;
        self.seen_prs.extend(prs.iter().map(|p| p.pr_key.clone()));
        self.notified.extend(out.iter().map(|c| c.pr_key.clone()));
        out
    }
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

impl Notifier for OsNotifier {
    fn notify(&self, n: DesktopNotification) {
        let spawned = std::thread::Builder::new()
            .name("prr-notify".into())
            .spawn(move || show(&n));
        if let Err(e) = spawned {
            report("cannot start thread", &e);
        }
    }
}

fn show(n: &DesktopNotification) {
    let mut note = notify_rust::Notification::new();
    note.appname("PR Reviewer").summary(&n.title).body(&n.body);
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        note.action("default", "Open");
        match note.show() {
            // Returns on click, close or expiry.
            Ok(handle) => handle.wait_for_action(|action| {
                if action == "default"
                    && let Err(e) = open::that(&n.url)
                {
                    report("cannot open the browser", &e);
                }
            }),
            Err(e) => report("cannot show", &e),
        }
    }
    // macOS and Windows: the toast shows, a click does not open the PR.
    #[cfg(not(all(unix, not(target_os = "macos"))))]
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

    /// A tracker that already did its baseline call over `prs`.
    fn baselined(prs: &[PrSummary], w: &HashSet<String>, mode: NotifyMode) -> NotifyTracker {
        let mut t = NotifyTracker::default();
        assert!(t.observe(prs, w, ME, mode).is_empty());
        t
    }

    #[test]
    fn the_first_call_is_baseline() {
        let w = watched(&["o/r"]);
        let mut t = NotifyTracker::default();
        let prs = [pr(1, "o/r", "bob", vec![Section::ReviewRequested])];
        assert!(t.observe(&prs, &w, ME, NotifyMode::AllNew).is_empty());
    }

    #[test]
    fn all_new_notifies_for_a_new_pr_once() {
        let w = watched(&["o/r"]);
        let mut prs = vec![pr(1, "o/r", "bob", vec![])];
        let mut t = baselined(&prs, &w, NotifyMode::AllNew);
        prs.push(pr(2, "o/r", "bob", vec![]));
        assert_eq!(keys(&t.observe(&prs, &w, ME, NotifyMode::AllNew)), [2]);
        // No repeat next cycle.
        assert!(t.observe(&prs, &w, ME, NotifyMode::AllNew).is_empty());
    }

    #[test]
    fn review_requests_ignore_a_plain_new_pr_but_catch_a_new_request() {
        let w = watched(&["o/r"]);
        let mut prs = vec![pr(1, "o/r", "bob", vec![])];
        let mut t = baselined(&prs, &w, NotifyMode::ReviewRequests);
        prs.push(pr(2, "o/r", "bob", vec![]));
        assert!(
            t.observe(&prs, &w, ME, NotifyMode::ReviewRequests)
                .is_empty()
        );
        // The review of the existing PR 1 gets requested.
        prs[0].sections = vec![Section::ReviewRequested];
        let c = t.observe(&prs, &w, ME, NotifyMode::ReviewRequests);
        assert_eq!(keys(&c), [1]);
        assert!(c[0].review_requested);
        assert!(
            t.observe(&prs, &w, ME, NotifyMode::ReviewRequests)
                .is_empty()
        );
    }

    #[test]
    fn own_and_closed_prs_are_skipped() {
        let w = watched(&["o/r"]);
        let mut t = baselined(&[], &w, NotifyMode::AllNew);
        let mut closed = pr(2, "o/r", "bob", vec![]);
        closed.state = PrState::Merged;
        let prs = [pr(1, "o/r", "ME", vec![]), closed];
        assert!(t.observe(&prs, &w, ME, NotifyMode::AllNew).is_empty());
    }

    #[test]
    fn a_fresh_repo_is_baseline() {
        let mut t = baselined(&[], &watched(&["o/r"]), NotifyMode::AllNew);
        let prs = [pr(1, "o/new", "bob", vec![]), pr(2, "o/r", "bob", vec![])];
        // `o/new` became watched in this call: its PRs are not news. `o/r` is.
        let c = t.observe(&prs, &watched(&["o/r", "o/new"]), ME, NotifyMode::AllNew);
        assert_eq!(keys(&c), [2]);
        // Later PRs of the new repo do notify.
        let prs = [
            pr(1, "o/new", "bob", vec![]),
            pr(2, "o/r", "bob", vec![]),
            pr(3, "o/new", "bob", vec![]),
        ];
        let c = t.observe(&prs, &watched(&["o/r", "o/new"]), ME, NotifyMode::AllNew);
        assert_eq!(keys(&c), [3]);
    }

    #[test]
    fn a_review_request_in_an_unwatched_repo_still_notifies() {
        let w = watched(&["o/r"]);
        let mut t = baselined(&[], &w, NotifyMode::ReviewRequests);
        let prs = [pr(1, "other/x", "bob", vec![Section::ReviewRequested])];
        assert_eq!(
            keys(&t.observe(&prs, &w, ME, NotifyMode::ReviewRequests)),
            [1]
        );
    }

    #[test]
    fn off_gives_nothing_but_still_tracks() {
        let w = watched(&["o/r"]);
        let mut prs = vec![pr(1, "o/r", "bob", vec![])];
        let mut t = baselined(&prs, &w, NotifyMode::Off);
        prs.push(pr(2, "o/r", "bob", vec![Section::ReviewRequested]));
        assert!(t.observe(&prs, &w, ME, NotifyMode::Off).is_empty());
        // Switching to all-new next cycle does not flood with what Off already saw.
        assert!(t.observe(&prs, &w, ME, NotifyMode::AllNew).is_empty());
        prs.push(pr(3, "o/r", "bob", vec![]));
        assert_eq!(keys(&t.observe(&prs, &w, ME, NotifyMode::AllNew)), [3]);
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

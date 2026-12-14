//! Desktop notifications for new PRs (decisions 224, 225).
//!
//! [`NotifyTracker`] decides, per account and in memory only, which PRs of a successful fetch
//! deserve a notification. [`send`] turns the candidates of a cycle into notifications, and a
//! [`Notifier`] shows them. The setting only gates sending: tracking always runs, so switching
//! the mode on never floods.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
#[cfg(all(unix, not(target_os = "macos")))]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(all(unix, not(target_os = "macos")))]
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
    /// Lowercased watched repos that were skipped (Bitbucket cap) or failed this cycle. Their PRs
    /// are absent from `prs` only because of that, so their review state is kept.
    pub unfetched_repos: HashSet<String>,
}

/// Decision 227: a draft that is marked ready for review notifies once as a new PR. With `false`
/// a draft that turns ready is silent (it counts as seen while it is a draft).
const NOTIFY_ON_READY: bool = true;

/// What one account has shown so far in this server run. A source notifies only after an earlier
/// successful fetch of it (its baseline). Only watched repos and the review-request feed are
/// sources: a PR that arrives only through a watched person never notifies as new.
#[derive(Debug, Default)]
pub struct NotifyTracker {
    /// Lowercased watched repos that were fetched completely in an earlier call.
    baselined_repos: HashSet<String>,
    review_feed_baselined: bool,
    /// Per lowercased repo: PR keys seen non-draft in a successful fetch of that repo.
    ever_ready: HashMap<String, HashSet<String>>,
    /// PR key -> lowercased repo, for PRs with the review-requested section at the last
    /// successful review-feed fetch.
    requested: HashMap<String, String>,
    /// PRs that got a review-request notification in this run.
    review_notified: HashSet<String>,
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
        let mut requested_now: HashMap<String, String> = HashMap::new();
        for pr in input.prs {
            let repo = pr.repo.to_lowercase();
            let is_requested = pr.sections.contains(&Section::ReviewRequested);
            if is_requested {
                requested_now.insert(pr.pr_key.clone(), repo.clone());
            }
            if mode == NotifyMode::Off
                || pr.author.login.eq_ignore_ascii_case(viewer_login)
                || pr.state != PrState::Open
            {
                continue;
            }
            let repo_fetched = input.fetched_repos.contains(&repo);
            let repo_baselined = self.baselined_repos.contains(&repo);
            // A repo fetched for the first time records its review state silently: Bitbucket's
            // review flag comes from each repo's own list, not from an account-wide feed.
            let review_hit = input.review_feed_ok
                && self.review_feed_baselined
                && is_requested
                && !self.requested.contains_key(&pr.pr_key)
                && !(repo_fetched && !repo_baselined);
            let new_hit = mode == NotifyMode::AllNew
                && !pr.draft
                && repo_fetched
                && repo_baselined
                && !self
                    .ever_ready
                    .get(&repo)
                    .is_some_and(|s| s.contains(&pr.pr_key))
                && !self.review_notified.contains(&pr.pr_key);
            if review_hit {
                self.review_notified.insert(pr.pr_key.clone());
            }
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
            let in_repo = || {
                input
                    .prs
                    .iter()
                    .filter(|p| p.repo.eq_ignore_ascii_case(repo))
            };
            let present: HashSet<&str> = in_repo().map(|p| p.pr_key.as_str()).collect();
            let set = self.ever_ready.entry(repo.clone()).or_default();
            set.retain(|k| present.contains(k.as_str()));
            set.extend(
                in_repo()
                    .filter(|p| !p.draft || !NOTIFY_ON_READY)
                    .map(|p| p.pr_key.clone()),
            );
        }
        self.baselined_repos
            .extend(input.fetched_repos.iter().cloned());
        // A repo that is no longer watched is forgotten, so watching it again baselines silently.
        // A skipped or failed repo is still watched and keeps its state.
        let watched =
            |r: &String| input.fetched_repos.contains(r) || input.unfetched_repos.contains(r);
        self.baselined_repos.retain(watched);
        self.ever_ready.retain(|r, _| watched(r));
        if input.review_feed_ok {
            // PRs of skipped repos are absent only because of the skip: keep their old state.
            for (key, repo) in &self.requested {
                if input.unfetched_repos.contains(repo) {
                    requested_now
                        .entry(key.clone())
                        .or_insert_with(|| repo.clone());
                }
            }
            self.requested = requested_now;
            self.review_feed_baselined = true;
            let present: HashSet<&str> = input.prs.iter().map(|p| p.pr_key.as_str()).collect();
            let requested = &self.requested;
            self.review_notified.retain(|k| {
                present.contains(k.as_str())
                    || requested
                        .get(k)
                        .is_some_and(|r| input.unfetched_repos.contains(r))
            });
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
#[cfg(all(unix, not(target_os = "macos")))]
pub const MAX_WAITERS: usize = 8;
/// A waiter gives up after this long and closes its notification.
#[cfg(all(unix, not(target_os = "macos")))]
pub const WAIT_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Every single D-Bus call on the notification thread gives up after this long, so
/// `WAIT_TIMEOUT` plus a few of these is the true upper bound of a thread.
#[cfg(all(unix, not(target_os = "macos")))]
pub const DBUS_CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// Counts the threads waiting for a click.
#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug, Default)]
pub struct Waiters(AtomicUsize);

/// Holds one waiter slot; the slot is free again when it drops.
#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug)]
pub struct WaiterGuard<'a>(&'a AtomicUsize);

#[cfg(all(unix, not(target_os = "macos")))]
impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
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

#[cfg(all(unix, not(target_os = "macos")))]
static WAITERS: Waiters = Waiters::new();
/// The "no waiter slot left" note is logged once.
#[cfg(all(unix, not(target_os = "macos")))]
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
            // Not `'` or `"`: a daemon without markup would show `Don&apos;t`.
            c => out.push(c),
        }
    }
    out
}

/// Escape the body unless the daemon says it has no `body-markup`. `caps` is `None` when the
/// capabilities call failed: escape then.
#[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
fn escape_wanted(caps: Option<&[String]>) -> bool {
    caps.is_none_or(|c| c.iter().any(|s| s == "body-markup"))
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

/// A signal of the freedesktop notification server we care about.
#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug, PartialEq, Eq)]
enum Signal {
    ActionInvoked(u32, String),
    Closed(u32),
}

/// How the wait for a click ended.
#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug, PartialEq, Eq)]
enum Waited {
    Action(String),
    Closed,
    /// No signal for `id` in time (the daemon may have restarted and forgotten us).
    TimedOut,
}

/// A signal together with the unique bus name that sent it.
#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug, PartialEq, Eq)]
struct Incoming {
    sender: Option<String>,
    signal: Signal,
}

/// Wait for a signal about notification `id` sent by `owner` (the unique name that owns the
/// notification service), but never longer than `timeout`, whatever the daemon does. Signals
/// from other senders are ignored. A stream that ends counts as closed.
#[cfg(all(unix, not(target_os = "macos")))]
async fn wait_for_signal(
    stream: &mut (impl tokio_stream::Stream<Item = Incoming> + Unpin),
    id: u32,
    owner: &str,
    timeout: Duration,
) -> Waited {
    use tokio_stream::StreamExt;
    let wait = async {
        loop {
            match stream.next().await {
                Some(m) if m.sender.as_deref() != Some(owner) => {}
                Some(Incoming {
                    signal: Signal::ActionInvoked(i, a),
                    ..
                }) if i == id => return Waited::Action(a),
                Some(Incoming {
                    signal: Signal::Closed(i),
                    ..
                }) if i == id => return Waited::Closed,
                Some(_) => {}
                None => return Waited::Closed,
            }
        }
    };
    tokio::time::timeout(timeout, wait)
        .await
        .unwrap_or(Waited::TimedOut)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn parse_signal(msg: &zbus::Message) -> Option<Incoming> {
    let header = msg.header();
    let signal = match header.member()?.as_str() {
        "ActionInvoked" => msg
            .body()
            .deserialize::<(u32, String)>()
            .ok()
            .map(|(i, a)| Signal::ActionInvoked(i, a))?,
        "NotificationClosed" => msg
            .body()
            .deserialize::<(u32, u32)>()
            .ok()
            .map(|(i, _)| Signal::Closed(i))?,
        _ => return None,
    };
    Some(Incoming {
        sender: header.sender().map(|s| s.as_str().to_owned()),
        signal,
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";

/// Run one D-Bus call under `limit`; a timeout or an error becomes a message naming `what`.
#[cfg(all(unix, not(target_os = "macos")))]
async fn bounded<T, E: std::fmt::Display>(
    what: &str,
    limit: Duration,
    call: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T, String> {
    match tokio::time::timeout(limit, call).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(format!("{what}: {e}")),
        Err(_) => Err(format!("{what}: timed out")),
    }
}

/// `GetCapabilities` on our own connection. A method call also starts an installed but stopped
/// daemon, so this is the explicit start.
#[cfg(all(unix, not(target_os = "macos")))]
async fn get_capabilities(conn: &zbus::Connection) -> Result<Vec<String>, String> {
    let call = async {
        let reply = conn
            .call_method(
                Some(NOTIFICATIONS),
                "/org/freedesktop/Notifications",
                Some(NOTIFICATIONS),
                "GetCapabilities",
                &(),
            )
            .await
            .map_err(|e| e.to_string())?;
        reply
            .body()
            .deserialize::<Vec<String>>()
            .map_err(|e| e.to_string())
    };
    bounded("GetCapabilities", DBUS_CALL_TIMEOUT, call).await
}

/// Without the `actions` capability a click action is pointless: send a plain notification.
/// `None` (the capabilities call failed) keeps the clickable try; the next call fails loudly.
#[cfg(all(unix, not(target_os = "macos")))]
fn has_actions(caps: Option<&[String]>) -> bool {
    caps.is_none_or(|c| c.iter().any(|s| s == "actions"))
}

/// The one connection already exists. Add the match rules, restricted to the notification
/// service, and resolve the unique name that owns it. Called before `Notify` so a fast click is
/// not missed.
#[cfg(all(unix, not(target_os = "macos")))]
async fn subscribe(conn: &zbus::Connection) -> Result<(zbus::MessageStream, String), String> {
    let proxy = bounded(
        "D-Bus proxy",
        DBUS_CALL_TIMEOUT,
        zbus::fdo::DBusProxy::new(conn),
    )
    .await?;
    let name = zbus::names::BusName::try_from(NOTIFICATIONS).map_err(|e| e.to_string())?;
    let owner = bounded(
        "GetNameOwner",
        DBUS_CALL_TIMEOUT,
        proxy.get_name_owner(name),
    )
    .await?
    .to_string();
    for member in ["ActionInvoked", "NotificationClosed"] {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(NOTIFICATIONS)
            .interface(NOTIFICATIONS)
            .member(member)
            .build();
        let rule = rule.map_err(|e| e.to_string())?;
        bounded("AddMatch", DBUS_CALL_TIMEOUT, proxy.add_match_rule(rule)).await?;
    }
    Ok((zbus::MessageStream::from(conn), owner))
}

/// `Notify` on `conn`; with `clickable` it carries a default action. Returns the id.
#[cfg(all(unix, not(target_os = "macos")))]
async fn send_notify(
    conn: &zbus::Connection,
    summary: &str,
    body: &str,
    clickable: bool,
) -> Result<u32, String> {
    let hints: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
    let actions: Vec<&str> = if clickable {
        vec!["default", "Open"]
    } else {
        Vec::new()
    };
    let args = (
        "PR Reviewer",
        0u32,
        "",
        summary,
        body,
        actions,
        hints,
        -1i32,
    );
    let call = conn.call_method(
        Some(NOTIFICATIONS),
        "/org/freedesktop/Notifications",
        Some(NOTIFICATIONS),
        "Notify",
        &args,
    );
    let reply = bounded("Notify", DBUS_CALL_TIMEOUT, call).await?;
    reply.body().deserialize::<u32>().map_err(|e| e.to_string())
}

/// Best effort: ask the daemon to close notification `id`, for at most a few seconds.
#[cfg(all(unix, not(target_os = "macos")))]
async fn close_by_id(conn: &zbus::Connection, id: u32) {
    let args = (id,);
    let call = conn.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "CloseNotification",
        &args,
    );
    if let Err(e) = bounded("CloseNotification", DBUS_CALL_TIMEOUT, call).await {
        report("cannot close", &e);
    }
}

/// How a clickable notification ended.
#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Debug, PartialEq, Eq)]
enum ShowOutcome {
    /// The default action was clicked; the payload is the result of opening the url.
    Clicked(Result<(), String>),
    ClosedWithoutClick,
    TimedOut,
    /// Shown as a plain notification (no click action): the daemon lacks `actions`, or all
    /// waiter slots are taken.
    ShownPlain,
    Failed(String),
}

/// The whole D-Bus part on one connection: connect, `GetCapabilities` (starts the daemon),
/// plain send when there is no `actions` capability, else take a waiter slot, `GetNameOwner`,
/// match rules, `Notify`, wait up to `timeout`. Every call is bounded by `DBUS_CALL_TIMEOUT`.
/// The waiter slot is taken only on the clickable path and is freed when this returns.
#[cfg(all(unix, not(target_os = "macos")))]
async fn run_show(
    n: &DesktopNotification,
    timeout: Duration,
    waiters: &Waiters,
    cap: usize,
) -> Result<Option<Waited>, String> {
    let conn = bounded("connect", DBUS_CALL_TIMEOUT, zbus::Connection::session()).await?;
    let caps = get_capabilities(&conn).await.ok();
    let body = if escape_wanted(caps.as_deref()) {
        escape_markup(&n.body)
    } else {
        n.body.clone()
    };
    let plain = async {
        send_notify(&conn, &n.title, &body, false)
            .await
            .map(|_| None)
            .map_err(|e| format!("cannot show: {e}"))
    };
    if !has_actions(caps.as_deref()) {
        return plain.await;
    }
    let Some(_slot) = waiters.try_acquire(cap) else {
        if !CAP_LOGGED.swap(true, Ordering::Relaxed) {
            tracing::debug!("desktop notification: too many waiting, shown without a click action");
        }
        return plain.await;
    };
    let (messages, owner) = subscribe(&conn)
        .await
        .map_err(|e| format!("cannot listen for clicks: {e}"))?;
    let id = send_notify(&conn, &n.title, &body, true)
        .await
        .map_err(|e| format!("cannot show: {e}"))?;
    // Our own wait with a hard deadline: it never hangs when the daemon restarted and no closed
    // signal comes.
    use tokio_stream::StreamExt;
    let mut signals = messages.filter_map(|m| m.ok().and_then(|m| parse_signal(&m)));
    let w = wait_for_signal(&mut signals, id, &owner, timeout).await;
    if w == Waited::TimedOut {
        close_by_id(&conn, id).await;
    }
    Ok(Some(w))
}

/// Show `n` through the production path (the slot logic included) and report how it ended.
/// Opens `n.url` on a click.
#[cfg(all(unix, not(target_os = "macos")))]
fn show_outcome(
    n: &DesktopNotification,
    timeout: Duration,
    waiters: &Waiters,
    cap: usize,
) -> ShowOutcome {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .enable_io()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return ShowOutcome::Failed(format!("cannot start a runtime: {e}")),
    };
    match rt.block_on(run_show(n, timeout, waiters, cap)) {
        Err(e) => ShowOutcome::Failed(e),
        Ok(None) => ShowOutcome::ShownPlain,
        Ok(Some(Waited::Action(a))) if a == "default" => {
            ShowOutcome::Clicked(open::that(&n.url).map_err(|e| e.to_string()))
        }
        Ok(Some(Waited::Action(_) | Waited::Closed)) => ShowOutcome::ClosedWithoutClick,
        Ok(Some(Waited::TimedOut)) => ShowOutcome::TimedOut,
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn show(n: &DesktopNotification) {
    match show_outcome(n, WAIT_TIMEOUT, &WAITERS, MAX_WAITERS) {
        ShowOutcome::Failed(e) => report("cannot show", &e),
        ShowOutcome::Clicked(Err(e)) => report("cannot open the browser", &e),
        _ => {}
    }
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
            unfetched_repos: HashSet::new(),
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
            unfetched_repos: watched(&["o/late"]),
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
                unfetched_repos: HashSet::new(),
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

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn no_actions_capability_means_a_plain_notification() {
        let caps = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(has_actions(Some(&caps(&["body", "actions"]))));
        assert!(!has_actions(Some(&caps(&["body", "body-markup"]))));
        assert!(!has_actions(Some(&[])));
        // The capabilities call failed: still try the clickable path.
        assert!(has_actions(None));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[tokio::test]
    async fn a_never_finishing_dbus_call_is_cut_off() {
        let never = std::future::pending::<Result<(), String>>();
        let err = bounded("Notify", Duration::from_millis(50), never)
            .await
            .unwrap_err();
        assert_eq!(err, "Notify: timed out");
        let ok = bounded("x", Duration::from_secs(1), async { Ok::<_, String>(3) }).await;
        assert_eq!(ok, Ok(3));
        let bad = bounded("x", Duration::from_secs(1), async { Err::<(), _>("boom") }).await;
        assert_eq!(bad, Err("x: boom".to_owned()));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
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
        assert_eq!(escape_markup(r#"<a href="x">"#), r#"&lt;a href="x"&gt;"#);
        // Quotes stay as typed: a daemon without markup would show `Don&apos;t`.
        assert_eq!(escape_markup("Don't \"x\""), "Don't \"x\"");
    }

    #[test]
    fn escaping_follows_the_daemon_capabilities() {
        let caps = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(escape_wanted(Some(&caps(&["body", "body-markup"]))));
        assert!(!escape_wanted(Some(&caps(&["body", "actions"]))));
        assert!(escape_wanted(None));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[tokio::test]
    async fn the_wait_ends_by_the_deadline_when_no_signal_comes() {
        let mut never = tokio_stream::pending::<Incoming>();
        let t = Duration::from_millis(50);
        let w = |signal| Incoming {
            sender: Some(":1.5".into()),
            signal,
        };
        assert_eq!(
            wait_for_signal(&mut never, 7, ":1.5", t).await,
            Waited::TimedOut
        );
        // Signals about other notifications do not end it either.
        use tokio_stream::StreamExt;
        let mut other = tokio_stream::iter([w(Signal::Closed(1))]).chain(tokio_stream::pending());
        assert_eq!(
            wait_for_signal(&mut other, 7, ":1.5", t).await,
            Waited::TimedOut
        );
        let mut click = tokio_stream::iter([
            w(Signal::ActionInvoked(1, "default".into())),
            w(Signal::ActionInvoked(7, "default".into())),
        ]);
        assert_eq!(
            wait_for_signal(&mut click, 7, ":1.5", t).await,
            Waited::Action("default".into())
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[tokio::test]
    async fn signals_from_another_sender_are_ignored() {
        use tokio_stream::StreamExt;
        let t = Duration::from_millis(50);
        let from = |s: Option<&str>| Incoming {
            sender: s.map(str::to_owned),
            signal: Signal::ActionInvoked(7, "default".into()),
        };
        // Our id, but from a stranger or with no sender: ignored.
        let mut fake =
            tokio_stream::iter([from(Some(":1.99")), from(None)]).chain(tokio_stream::pending());
        assert_eq!(
            wait_for_signal(&mut fake, 7, ":1.5", t).await,
            Waited::TimedOut
        );
        // The stranger first, then the real service: the click counts.
        let mut both = tokio_stream::iter([from(Some(":1.99")), from(Some(":1.5"))]);
        assert_eq!(
            wait_for_signal(&mut both, 7, ":1.5", t).await,
            Waited::Action("default".into())
        );
    }

    #[test]
    fn an_unwatched_repo_is_forgotten_and_baselines_silently_again() {
        let m = NotifyMode::AllNew;
        let both = watched(&["o/r", "o/b"]);
        let prs = [
            pr(1, "o/r", "bob", vec![]),
            pr(2, "o/b", "bob", vec![Section::ReviewRequested]),
        ];
        let mut t = baselined(&prs, &both, m);
        // `o/b` is no longer watched for a cycle; a PR opens in it meanwhile.
        let only_r = watched(&["o/r"]);
        let during = [pr(1, "o/r", "bob", vec![])];
        assert!(t.observe(&ok(&during, &only_r), ME, m).is_empty());
        // Watched again: its PRs (old and new) and old review request are baseline, not news.
        let back = [
            pr(1, "o/r", "bob", vec![]),
            pr(2, "o/b", "bob", vec![Section::ReviewRequested]),
            pr(3, "o/b", "bob", vec![]),
        ];
        assert!(t.observe(&ok(&back, &both), ME, m).is_empty());
        // After that it notifies as usual.
        let more = [back.as_slice(), &[pr(4, "o/b", "bob", vec![])]].concat();
        assert_eq!(keys(&t.observe(&ok(&more, &both), ME, m)), [4]);
    }

    #[test]
    fn a_repo_only_skipped_for_a_cycle_keeps_its_baseline() {
        let m = NotifyMode::AllNew;
        let both = watched(&["o/r", "o/b"]);
        let prs = [pr(1, "o/r", "bob", vec![]), pr(2, "o/b", "bob", vec![])];
        let mut t = baselined(&prs, &both, m);
        let only_r = [pr(1, "o/r", "bob", vec![])];
        let skipped = Observation {
            prs: &only_r,
            fetched_repos: watched(&["o/r"]),
            review_feed_ok: true,
            unfetched_repos: watched(&["o/b"]),
        };
        assert!(t.observe(&skipped, ME, m).is_empty());
        // Back, with a new PR: it still notifies (no re-baseline).
        let back = [
            pr(1, "o/r", "bob", vec![]),
            pr(2, "o/b", "bob", vec![]),
            pr(3, "o/b", "bob", vec![]),
        ];
        assert_eq!(keys(&t.observe(&ok(&back, &both), ME, m)), [3]);
    }

    fn ready_drafts_setup(mode: NotifyMode) -> (HashSet<String>, Vec<PrSummary>, NotifyTracker) {
        let w = watched(&["o/r"]);
        let mut draft = pr(1, "o/r", "bob", vec![]);
        draft.draft = true;
        let prs = vec![draft];
        let t = baselined(&prs, &w, mode);
        (w, prs, t)
    }

    #[test]
    fn a_new_repo_records_review_state_silently_then_notifies_new_requests() {
        let m = NotifyMode::ReviewRequests;
        let mut t = baselined(&[], &watched(&["o/r"]), m);
        let w = watched(&["o/r", "o/new"]);
        // First fetch of `o/new` shows an old review request: baseline.
        let mut prs = vec![pr(1, "o/new", "bob", vec![Section::ReviewRequested])];
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
        // A review newly requested there next cycle does notify.
        prs.push(pr(2, "o/new", "bob", vec![]));
        prs[1].sections = vec![Section::ReviewRequested];
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, m)), [2]);
    }

    #[test]
    fn a_repo_skipped_by_the_cap_records_review_state_silently_when_first_fetched() {
        let m = NotifyMode::ReviewRequests;
        let w = watched(&["o/r", "o/late"]);
        let skipped = |prs| Observation {
            prs,
            fetched_repos: watched(&["o/r"]),
            review_feed_ok: true,
            unfetched_repos: watched(&["o/late"]),
        };
        let mut t = NotifyTracker::default();
        assert!(t.observe(&skipped(&[]), ME, m).is_empty());
        assert!(t.observe(&skipped(&[]), ME, m).is_empty());
        let mut prs = vec![pr(7, "o/late", "bob", vec![Section::ReviewRequested])];
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
        prs.push(pr(8, "o/late", "bob", vec![Section::ReviewRequested]));
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, m)), [8]);
    }

    #[test]
    fn a_baselined_repo_skipped_one_cycle_does_not_refire_its_review_requests() {
        let m = NotifyMode::ReviewRequests;
        let w = watched(&["o/r", "o/b"]);
        let prs = [
            pr(1, "o/r", "bob", vec![]),
            pr(2, "o/b", "bob", vec![Section::ReviewRequested]),
        ];
        let mut t = baselined(&prs, &w, m);
        // `o/b` is skipped: its PR is absent from the cycle, the review feed is ok.
        let only_r = [pr(1, "o/r", "bob", vec![])];
        let skipped = Observation {
            prs: &only_r,
            fetched_repos: watched(&["o/r"]),
            review_feed_ok: true,
            unfetched_repos: watched(&["o/b"]),
        };
        assert!(t.observe(&skipped, ME, m).is_empty());
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
    }

    #[test]
    fn drafts_are_silent_in_all_new_and_notify_when_marked_ready_once() {
        let m = NotifyMode::AllNew;
        let (w, mut prs, mut t) = ready_drafts_setup(m);
        // A new draft: silent.
        let mut d2 = pr(2, "o/r", "bob", vec![]);
        d2.draft = true;
        prs.push(d2);
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
        // Both marked ready later (one existed at baseline): each notifies once.
        prs[0].draft = false;
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, m)), [1]);
        prs[1].draft = false;
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, m)), [2]);
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
        // Ready -> draft -> ready does not repeat.
        prs[0].draft = true;
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
        prs[0].draft = false;
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
    }

    #[test]
    fn a_draft_with_a_review_request_notifies_in_both_modes() {
        for m in [NotifyMode::ReviewRequests, NotifyMode::AllNew] {
            let (w, mut prs, mut t) = ready_drafts_setup(m);
            prs[0].sections = vec![Section::ReviewRequested];
            let c = t.observe(&ok(&prs, &w), ME, m);
            assert_eq!(keys(&c), [1]);
            assert!(c[0].review_requested);
        }
    }

    #[test]
    fn a_draft_notified_by_review_request_is_silent_when_marked_ready() {
        let m = NotifyMode::AllNew;
        let (w, mut prs, mut t) = ready_drafts_setup(m);
        prs[0].sections = vec![Section::ReviewRequested];
        assert_eq!(keys(&t.observe(&ok(&prs, &w), ME, m)), [1]);
        prs[0].draft = false;
        assert!(t.observe(&ok(&prs, &w), ME, m).is_empty());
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

    /// Sends one real notification through the production Linux path and waits up to 5 minutes
    /// for a click. Run by hand:
    /// `cargo test -p prr-server --lib manual_click_check -- --ignored --nocapture`
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    #[ignore = "needs a desktop session and a human click"]
    fn manual_click_check() {
        let url = "https://example.com/";
        let n = DesktopNotification {
            title: "PR Reviewer click check".into(),
            body: "Click this notification (within 5 minutes).".into(),
            url: url.into(),
        };
        // The production path (slot logic included) on its own thread, joined for the outcome.
        let outcome = std::thread::spawn(move || {
            show_outcome(&n, Duration::from_secs(5 * 60), &WAITERS, MAX_WAITERS)
        })
        .join()
        .unwrap_or_else(|_| ShowOutcome::Failed("the notification thread panicked".into()));
        match outcome {
            ShowOutcome::ShownPlain => {
                println!("SHOWN WITHOUT CLICK ACTION (daemon lacks actions)");
            }
            ShowOutcome::Clicked(Ok(())) => println!("CLICK RECEIVED, opened {url}"),
            ShowOutcome::Clicked(Err(e)) => println!("FAILED: click received, cannot open: {e}"),
            ShowOutcome::ClosedWithoutClick => println!("CLOSED WITHOUT CLICK"),
            ShowOutcome::TimedOut => println!("TIMEOUT"),
            ShowOutcome::Failed(e) => println!("FAILED: {e}"),
        }
    }
}

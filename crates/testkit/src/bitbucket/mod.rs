//! A fake Bitbucket Cloud on `httpmock` with hand-written, synthetic fixtures (workspace
//! `prr-sandbox`, repos `api` and `web`). Mirrors [`crate::FakeGitHub`]: canned tokens, a fixed
//! port start for e2e, in-memory write state, a switch to fail the Nth write, a 555 file, a 429
//! mode and the async merge with task-status.
//!
//! One catch-all mock routes every request (see `routes.rs`), so extra mocks added through
//! [`FakeBitbucket::server`] lose against it (the first mock registered wins in `httpmock`).
//! Use the switches below instead. All paths are served under `/2.0`; the prefix is optional on
//! requests.

use std::sync::{Arc, Mutex, MutexGuard};

use base64::Engine as _;
use httpmock::{HttpMockRequest, MockServer};
use serde_json::Value;
use tokio::net::TcpListener;

mod routes;
mod state;

use state::State;
pub use state::WriteRecord;

/// Atlassian account email that goes with every canned token (Basic auth user name).
pub const EMAIL: &str = "tester@example.invalid";
/// Token that may read and write.
pub const VALID_TOKEN: &str = "ATATT-FAKEvalid00000000000000000000000";
/// Token that gets `401`.
pub const INVALID_TOKEN: &str = "ATATT-FAKEinvalid000000000000000000000";
/// Token that may read; every write gets `403` (missing `write:pullrequest:bitbucket`).
pub const READ_ONLY_TOKEN: &str = "ATATT-FAKEreadonly00000000000000000000";

pub const WORKSPACE: &str = "prr-sandbox";
pub const VIEWER_NICKNAME: &str = "prr-tester";
pub const VIEWER_ACCOUNT_ID: &str = "712020:11111111-aaaa-4bbb-8ccc-000000000001";
pub const VIEWER_UUID: &str = "{11111111-aaaa-4bbb-8ccc-000000000001}";
/// A path whose per-file diff answers `555`; it is also part of the whole diff of `api#1`.
pub const HUGE_FILE: &str = "data/huge-export.json";
/// Number of files of `api#3`: 520, so the diffstat has two pages at `pagelen=500`.
pub const MANY_FILES: usize = 520;

/// `Authorization` header value for `token` with the canned email.
pub fn auth_header(token: &str) -> String {
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{EMAIL}:{token}"))
    )
}

/// A mock Bitbucket with the standard fixtures mounted.
pub struct FakeBitbucket {
    server: MockServer,
    /// `http://127.0.0.1:<port>`, no trailing slash.
    root: String,
    state: Arc<Mutex<State>>,
}

impl FakeBitbucket {
    /// Start on a free port (pooled by `httpmock`).
    pub async fn start() -> Self {
        let server = MockServer::start_async().await;
        let state = Arc::new(Mutex::new(State::seed()));
        Self::mount(&server, &state).await;
        let root = server.base_url();
        Self {
            server,
            root,
            state,
        }
    }

    /// Start reachable on a fixed port. Runs until the process exits. The local mock server
    /// (closures keep the state) sits behind a plain TCP forwarder, as for the fake GitHub.
    pub async fn start_on(port: u16) -> Result<Self, String> {
        let server = MockServer::start_async().await;
        let state = Arc::new(Mutex::new(State::seed()));
        Self::mount(&server, &state).await;
        let listener = TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|e| format!("cannot bind 127.0.0.1:{port}: {e}"))?;
        let bound = listener.local_addr().map_err(|e| e.to_string())?.port();
        tokio::spawn(crate::forward(
            listener,
            format!("{}:{}", server.host(), server.port()),
        ));
        Ok(Self {
            server,
            root: format!("http://127.0.0.1:{bound}"),
            state,
        })
    }

    async fn mount(server: &MockServer, state: &Arc<Mutex<State>>) {
        let state = state.clone();
        server
            .mock_async(move |when, then| {
                when.any_request();
                then.respond_with(move |req: &HttpMockRequest| routes::handle(&state, req));
            })
            .await;
    }

    /// The API base URL, `http://127.0.0.1:<port>/2.0`, no trailing slash. This is what replaces
    /// `https://api.bitbucket.org/2.0` in the client.
    pub fn base_url(&self) -> String {
        format!("{}/2.0", self.root)
    }

    /// `http://127.0.0.1:<port>`, no trailing slash.
    pub fn root_url(&self) -> String {
        self.root.clone()
    }

    /// The underlying server (extra mocks lose against the catch-all route).
    pub fn server(&self) -> &MockServer {
        &self.server
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Back to the seeded fixtures: write state, counters and every switch.
    pub fn reset(&self) {
        *self.st() = State::seed();
    }

    /// Make the `n`th write from now on (1 = the next one) answer `500` and not apply. One shot.
    /// `None` clears it. Reads and `403` writes of the read-only token do not count.
    pub fn fail_nth_write(&self, n: Option<u32>) {
        self.st().fail_in = n;
    }

    /// The `n`th write from now on (1 = the next one) is applied, but its answer is lost: the
    /// client gets `504`. One shot, `None` clears it. The write shows in [`Self::writes`].
    pub fn lose_response_of_nth_write(&self, n: Option<u32>) {
        self.st().lose_in = n;
    }

    /// Move the source branch of a PR to a new commit (a push): `source.commit.hash` becomes
    /// `short_hash`, and the PR's diffstat gains one added file `pushed/<short_hash>.txt` (the
    /// push changed the diff). Returns false for an unknown PR.
    pub fn push_commit(&self, repo: &str, id: u64, short_hash: &str) -> bool {
        match self.st().prs.get_mut(&(repo.to_owned(), id)) {
            Some(d) => {
                d.pr["source"]["commit"]["hash"] = serde_json::json!(short_hash);
                d.record_activity(
                    "update",
                    serde_json::json!({
                        "state": "OPEN",
                        "source": { "commit": { "type": "commit", "hash": short_hash } },
                    }),
                );
                d.diffstat.push(state::entry(
                    "added",
                    1,
                    0,
                    &format!("pushed/{short_hash}.txt"),
                ));
                true
            }
            None => false,
        }
    }

    /// Answer `GET .../activity` with `500` (or normally again).
    pub fn fail_activity_calls(&self, on: bool) {
        self.st().activity_fails = on;
    }

    /// Requests to `GET .../activity` so far (failed ones count).
    pub fn activity_calls(&self) -> u32 {
        self.st().activity_calls
    }

    /// Serve the activity feed oldest first instead of newest first.
    pub fn set_activity_oldest_first(&self, on: bool) {
        self.st().activity_oldest_first = on;
    }

    /// Page size of the activity feed (default 10; a request `pagelen` wins).
    pub fn set_activity_pagelen(&self, n: usize) {
        self.st().activity_pagelen = n;
    }

    /// Give the viewer an approval on a PR from outside prr, as if done in the Bitbucket UI:
    /// `participated_on` is the fake's current time. Returns false for an unknown PR.
    pub fn approve_as_viewer(&self, repo: &str, id: u64) -> bool {
        match self.st().prs.get_mut(&(repo.to_owned(), id)) {
            Some(d) => {
                routes::set_my_state(d, true, Some("approved"));
                true
            }
            None => false,
        }
    }

    /// Make `GET /workspaces/{ws}/pullrequests/{id}` answer `status` for this person (UUID with
    /// braces or `account_id`); `None` clears it. For the watched-people poll (M6b).
    pub fn fail_author_calls(&self, id: &str, status: Option<u16>) {
        let mut st = self.st();
        match status {
            Some(s) => st.author_fails.insert(id.to_owned(), s),
            None => st.author_fails.remove(id),
        };
    }

    /// Make only this person's per-author PR call answer `429` (with `Retry-After` when given);
    /// every other request keeps working. `None` clears it.
    pub fn rate_limit_author_calls(&self, id: &str, retry_after_secs: Option<Option<u64>>) {
        let mut st = self.st();
        match retry_after_secs {
            Some(r) => st.author_rate_limits.insert(id.to_owned(), r),
            None => st.author_rate_limits.remove(id),
        };
    }

    /// Ids (as decoded from the path) of the per-author PR calls so far, failed ones included.
    pub fn author_calls(&self) -> Vec<String> {
        self.st().author_calls.clone()
    }

    /// Workspace of each per-author call so far, in call order.
    pub fn author_call_workspaces(&self) -> Vec<String> {
        self.st().author_call_workspaces.clone()
    }

    /// Serve per-author PR lists in pages of `n` (ignores `pagelen`); `None` restores it.
    pub fn set_author_page_cap(&self, n: Option<usize>) {
        self.st().author_page_cap = n;
    }

    /// Make `GET /user/workspaces` list `n_workspaces` synthetic workspaces `ws-01..` (instead of
    /// `prr-sandbox`), each with `repos_per_workspace` repos `repo-001..`. Calling it again
    /// replaces the earlier set.
    pub fn add_workspaces(&self, n_workspaces: usize, repos_per_workspace: usize) {
        self.st().extra_workspaces = (1..=n_workspaces)
            .map(|i| (format!("ws-{i:02}"), repos_per_workspace))
            .collect();
    }

    /// Make `GET /repositories/{slug}` answer `500` (the workspace's repo listing fails).
    pub fn fail_workspace(&self, slug: &str) {
        self.fail_workspace_with(slug, 500);
    }

    /// Make `GET /repositories/{slug}` answer `status` (e.g. `403`).
    pub fn fail_workspace_with(&self, slug: &str, status: u16) {
        self.st()
            .failing_workspaces
            .push((slug.to_owned(), status, None));
    }

    /// Make the next `times` calls of `GET /repositories/{slug}` answer `status`, then work.
    pub fn fail_workspace_times(&self, slug: &str, status: u16, times: u32) {
        self.st()
            .failing_workspaces
            .push((slug.to_owned(), status, Some(times)));
    }

    /// `GET /repositories/{ws}` calls so far as `(workspace, raw query)`, failed ones included.
    pub fn repo_list_calls(&self) -> Vec<(String, String)> {
        self.st().repo_list_calls.clone()
    }

    /// Requests to `GET /workspaces/{ws}/members` so far.
    pub fn members_calls(&self) -> u32 {
        self.st().members_calls
    }

    /// Answer every request `429` with a plain-text body, with `Retry-After` when given.
    pub fn rate_limit(&self, retry_after_secs: Option<u64>) {
        self.st().rate_limit = Some(retry_after_secs);
    }

    /// Back to normal after [`Self::rate_limit`].
    pub fn clear_rate_limit(&self) {
        self.st().rate_limit = None;
    }

    /// Add `X-RateLimit-NearLimit: true` to every answer.
    pub fn near_limit(&self, on: bool) {
        self.st().near_limit = on;
    }

    /// Accept (default) or refuse with `400` a comment with `inline: {path}` only, to test the
    /// "(file) " fallback.
    pub fn allow_file_comments(&self, on: bool) {
        self.st().file_comments = on;
    }

    /// Every poll of `/merge/task-status/{id}` answers this error status (`None` clears it). The
    /// `POST /merge` is still accepted with `202`, so the merge is under way on the forge.
    pub fn fail_merge_polls(&self, status: Option<u16>) {
        self.st().merge_poll_status = status;
    }

    /// How many polls of `/merge/task-status/{id}` answer `PENDING` before `SUCCESS`
    /// (default 1). The PR turns `MERGED` on the `SUCCESS` poll.
    pub fn merge_pending_polls(&self, n: u32) {
        self.st().merge_polls = n;
    }

    /// Successful writes so far, oldest first (method, path with query, JSON body or null).
    pub fn writes(&self) -> Vec<WriteRecord> {
        self.st().writes.clone()
    }

    /// Writes seen, including the failed ones (`500` by the switch).
    pub fn write_attempts(&self) -> u32 {
        self.st().attempts
    }

    /// The PR as the API shows it now (state, participants, counts), `None` for an unknown PR.
    pub fn pr(&self, repo: &str, id: u64) -> Option<Value> {
        self.st().prs.get(&(repo.to_owned(), id)).map(|d| d.view())
    }

    /// Every comment of the PR now, deleted ones included.
    pub fn comments(&self, repo: &str, id: u64) -> Vec<Value> {
        self.st()
            .prs
            .get(&(repo.to_owned(), id))
            .map(|d| d.comments.clone())
            .unwrap_or_default()
    }

    /// Every task of the PR now.
    pub fn tasks(&self, repo: &str, id: u64) -> Vec<Value> {
        self.st()
            .prs
            .get(&(repo.to_owned(), id))
            .map(|d| d.tasks.clone())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;

//! Look-alike PRs for the bulk screen (M7), behind `PRR_FAKE_CLUSTERS=1`.
//!
//! Without the variable nothing here is reachable, so every other e2e spec and Rust test keeps its
//! data. With it the inbox gains dependabot lodash bumps across several repositories (one
//! deviating, one with CI failing, one draft), enough for a cluster with a representative.

use serde_json::{Value, json};

/// Env var that switches the extra PRs on.
pub const ENV: &str = "PRR_FAKE_CLUSTERS";

/// True when `PRR_FAKE_CLUSTERS` is set to anything but `0` or empty.
pub fn enabled() -> bool {
    std::env::var(ENV).is_ok_and(|v| !v.is_empty() && v != "0")
}

/// How one extra PR differs from the rest.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plain,
    /// Also adds a `postinstall` script.
    Deviates,
    CiFailing,
    Draft,
}

struct Spec {
    key: &'static str,
    number: u64,
    node_id: &'static str,
    head: &'static str,
    created: &'static str,
    kind: Kind,
    /// The viewer opened every file already (representative and sample ticks).
    viewed: bool,
}

#[rustfmt::skip]
const SPECS: [Spec; 6] = [
    Spec { key: "acme/web#2301", number: 2301, node_id: "PR_kwDOCluster2301", head: "c2301c2301c2301c2301c2301c2301c2301c2301", created: "2026-12-04T08:00:00Z", kind: Kind::Plain, viewed: true },
    Spec { key: "acme/api#4409", number: 4409, node_id: "PR_kwDOCluster4409", head: "c4409c4409c4409c4409c4409c4409c4409c4409", created: "2026-12-04T08:05:00Z", kind: Kind::Plain, viewed: true },
    Spec { key: "acme/docs#310", number: 310, node_id: "PR_kwDOCluster0310", head: "c0310c0310c0310c0310c0310c0310c0310c0310", created: "2026-12-04T08:10:00Z", kind: Kind::Plain, viewed: true },
    Spec { key: "acme/infra#316", number: 316, node_id: "PR_kwDOCluster0316", head: "c0316c0316c0316c0316c0316c0316c0316c0316", created: "2026-12-04T08:15:00Z", kind: Kind::Deviates, viewed: false },
    Spec { key: "acme/web-admin#771", number: 771, node_id: "PR_kwDOCluster0771", head: "c0771c0771c0771c0771c0771c0771c0771c0771", created: "2026-12-04T08:20:00Z", kind: Kind::CiFailing, viewed: true },
    Spec { key: "acme/mobile#590", number: 590, node_id: "PR_kwDOCluster0590", head: "c0590c0590c0590c0590c0590c0590c0590c0590", created: "2026-12-04T08:25:00Z", kind: Kind::Draft, viewed: false },
];

const PACKAGE_JSON: &str = "@@ -14,7 +14,7 @@\n   \"dependencies\": {\n     \"express\": \"^4.18.2\",\n-    \"lodash\": \"^4.17.20\",\n+    \"lodash\": \"^4.17.21\",\n     \"zod\": \"^3.22.4\"\n   }\n }";
const PACKAGE_JSON_DEVIATES: &str = "@@ -14,7 +14,8 @@\n   \"dependencies\": {\n     \"express\": \"^4.18.2\",\n-    \"lodash\": \"^4.17.20\",\n+    \"lodash\": \"^4.17.21\",\n+    \"postinstall\": \"node scripts/setup.js\",\n     \"zod\": \"^3.22.4\"\n   }\n }";
const LOCKFILE: &str = "@@ -210,9 +210,9 @@\n   lodash.merge@4.6.2:\n     resolution: {integrity: sha512-0KpjqXRVvrYyCsX1swR/XTK0va6VQkQM6MNo7PqW77ByjAhoARA8EfrP1N4+KlKj8YS0ZUCtRT/YUuhyYDujIQ==}\n \n-  lodash@4.17.20:\n-    resolution: {integrity: sha512-PlhdFcillOINfeV7Ni6oF1TAEayyZBoZ8bcshTHqOYJYlrqzRK5hagpagky5o4HfCzzd1TRkXPMFq6cKk9rGmA==}\n+  lodash@4.17.21:\n+    resolution: {integrity: sha512-v2kDEe57lecTulaDIuNTPy3Ry4gLGJ6Z1O3vE1krgXZNrsQ+LFTGHVxVjcXPs17LhbZVGedAJv8XZ1tvj5FvSg==}\n \n   long@5.2.3:";

fn spec(key: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.key == key)
}

/// Keys of the extra PRs, in inbox order.
pub fn keys() -> Vec<&'static str> {
    SPECS.iter().map(|s| s.key).collect()
}

/// The search node of an extra PR, or `None` when the switch is off or the key is not one of them.
pub fn node(key: &str) -> Option<Value> {
    if !enabled() {
        return None;
    }
    let s = spec(key)?;
    let repo = key.split('#').next().unwrap_or(key);
    let state = if s.kind == Kind::CiFailing {
        "FAILURE"
    } else {
        "SUCCESS"
    };
    let (add, del) = if s.kind == Kind::Deviates {
        (4, 3)
    } else {
        (3, 3)
    };
    Some(json!({
        "id": s.node_id,
        "number": s.number,
        "url": format!("https://github.com/{repo}/pull/{}", s.number),
        "title": "Bump lodash from 4.17.20 to 4.17.21",
        "state": "OPEN",
        "isDraft": s.kind == Kind::Draft,
        "createdAt": s.created,
        "updatedAt": s.created,
        "headRefOid": s.head,
        "baseRefOid": "0000000000000000000000000000000000000000",
        "additions": add,
        "deletions": del,
        "changedFiles": 2,
        "totalCommentsCount": 0,
        "reviewDecision": "REVIEW_REQUIRED",
        "repository": { "nameWithOwner": repo },
        "author": { "login": "dependabot[bot]", "__typename": "Bot", "avatarUrl": "https://avatars.githubusercontent.com/in/29110?v=4" },
        "authorAssociation": "NONE",
        "files": { "totalCount": 2, "pageInfo": { "hasNextPage": false, "endCursor": null }, "nodes": [ { "path": "package.json" }, { "path": "pnpm-lock.yaml" } ] },
        "labels": { "nodes": [ { "name": "dependencies", "color": "0366d6" } ] },
        "latestReviews": { "nodes": [] },
        "commits": { "nodes": [ { "commit": { "statusCheckRollup": { "state": state } } } ] }
    }))
}

/// All extra nodes (empty when the switch is off), for the inbox search.
pub fn nodes() -> Vec<Value> {
    SPECS.iter().filter_map(|s| node(s.key)).collect()
}

/// PR node id for the viewed mutations.
pub fn node_id(key: &str) -> Option<&'static str> {
    if enabled() {
        spec(key).map(|s| s.node_id)
    } else {
        None
    }
}

/// Files of an extra PR: `(path, patch, viewed state)`.
pub fn files(key: &str) -> Option<Vec<(&'static str, &'static str, &'static str)>> {
    if !enabled() {
        return None;
    }
    let s = spec(key)?;
    let viewed = if s.viewed { "VIEWED" } else { "UNVIEWED" };
    let pkg = if s.kind == Kind::Deviates {
        PACKAGE_JSON_DEVIATES
    } else {
        PACKAGE_JSON
    };
    Some(vec![
        ("package.json", pkg, viewed),
        ("pnpm-lock.yaml", LOCKFILE, viewed),
    ])
}

//! PR tasks (M4 spec 9): read and write.

use prr_core::model::{PrRef, Task, TaskState};
use prr_forge::{ForgeError, ForgeResult};
use serde_json::json;

use crate::client::{BitbucketClient, pagelen};
use crate::mapping::{author, ts};
use crate::review::pr_path;
use crate::wire::WireTask;
use crate::write::num_id;

pub fn map_task(t: &WireTask) -> Option<Task> {
    let resolved = t.state.as_deref() == Some("RESOLVED");
    Some(Task {
        id: t.id?.to_string(),
        body: t
            .content
            .as_ref()
            .and_then(|c| c.raw.clone())
            .unwrap_or_default(),
        state: if resolved {
            TaskState::Resolved
        } else {
            TaskState::Open
        },
        author: author(t.creator.as_ref()),
        created_at: ts(t.created_on.as_deref()),
        resolved_by: t.resolved_by.as_ref().map(|u| author(Some(u))),
        resolved_at: t.resolved_on.as_deref().map(|d| ts(Some(d))),
        comment_id: t.comment.as_ref().and_then(|c| c.id).map(|i| i.to_string()),
    })
}

/// Maps and orders tasks: open first, each group oldest first.
pub fn map_tasks(wire: &[WireTask]) -> Vec<Task> {
    let mut tasks: Vec<Task> = wire.iter().filter_map(map_task).collect();
    tasks.sort_by_key(|t| (t.state == TaskState::Resolved, t.created_at));
    tasks
}

/// Number of open tasks (the Conversation badge).
pub fn open_count(tasks: &[Task]) -> u32 {
    u32::try_from(tasks.iter().filter(|t| t.state == TaskState::Open).count()).unwrap_or(u32::MAX)
}

pub async fn list_tasks(client: &BitbucketClient, pr: &PrRef) -> ForgeResult<Vec<Task>> {
    let wire: Vec<WireTask> = client
        .get_all(&format!("{}/tasks", pr_path(pr)?), pagelen::TASKS)
        .await?;
    Ok(map_tasks(&wire))
}

// ---- writes (spec 7). No disclosure note on tasks (decision 99). ----

fn one(v: serde_json::Value) -> ForgeResult<Task> {
    let wire: WireTask =
        serde_json::from_value(v).map_err(|e| ForgeError::Decode(e.to_string()))?;
    map_task(&wire).ok_or_else(|| ForgeError::Decode("task without id".into()))
}

fn empty_body() -> ForgeError {
    ForgeError::Http {
        status: 422,
        message: "a task needs text".into(),
    }
}

/// `POST /tasks`, optionally attached to a comment.
pub async fn create_task(
    client: &BitbucketClient,
    pr: &PrRef,
    body: &str,
    comment_id: Option<&str>,
) -> ForgeResult<Task> {
    let raw = body.trim();
    if raw.is_empty() {
        return Err(empty_body());
    }
    let mut req = json!({ "content": { "raw": raw } });
    if let Some(c) = comment_id {
        req["comment"] = json!({ "id": num_id(c)? });
    }
    one(client
        .post_json(&format!("{}/tasks", pr_path(pr)?), &req)
        .await?)
}

/// `PUT /tasks/{id}` with `RESOLVED` or `UNRESOLVED`.
pub async fn set_task_state(
    client: &BitbucketClient,
    pr: &PrRef,
    id: &str,
    resolved: bool,
) -> ForgeResult<Task> {
    let state = if resolved { "RESOLVED" } else { "UNRESOLVED" };
    one(client
        .put_json(
            &format!("{}/tasks/{}", pr_path(pr)?, num_id(id)?),
            &json!({ "state": state }),
        )
        .await?)
}

/// `PUT /tasks/{id}` with new text.
pub async fn edit_task(
    client: &BitbucketClient,
    pr: &PrRef,
    id: &str,
    body: &str,
) -> ForgeResult<Task> {
    let raw = body.trim();
    if raw.is_empty() {
        return Err(empty_body());
    }
    one(client
        .put_json(
            &format!("{}/tasks/{}", pr_path(pr)?, num_id(id)?),
            &json!({ "content": { "raw": raw } }),
        )
        .await?)
}

pub async fn delete_task(client: &BitbucketClient, pr: &PrRef, id: &str) -> ForgeResult<()> {
    client
        .delete_path(&format!("{}/tasks/{}", pr_path(pr)?, num_id(id)?))
        .await
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn open_first_and_counted() {
        let w: Vec<WireTask> = serde_json::from_value(json!([
            {"id": 1, "state": "RESOLVED", "created_on": "2026-12-01T00:00:00+00:00",
             "resolved_on": "2026-12-02T00:00:00+00:00", "comment": {"id": 3},
             "content": {"raw": "done"}},
            {"id": 2, "state": "UNRESOLVED", "created_on": "2026-12-03T00:00:00+00:00",
             "content": {"raw": "todo"}},
        ]))
        .unwrap();
        let t = map_tasks(&w);
        assert_eq!(t[0].id, "2");
        assert_eq!(t[1].comment_id.as_deref(), Some("3"));
        assert!(t[1].resolved_at.is_some());
        assert_eq!(open_count(&t), 1);
    }
}

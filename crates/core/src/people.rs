//! Watched people (M6b, decisions 152-168): named groups of people per forge account, the
//! tables `watched_group` and `watched_author`, and the request and response shapes of the
//! `/api/people` routes. Re-exported from `model`.

use jiff::Timestamp;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::db::{Db, DbResult, ts_col, ts_text};

/// One person in a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WatchedPerson {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub group_id: i64,
    /// Bitbucket: UUID with braces. GitHub: node id.
    pub user_id: String,
    /// Bitbucket: `account_id` (the path id fallback). GitHub: the login used in `author:`.
    pub login: String,
    #[ts(optional)]
    pub display_name: Option<String>,
    #[ts(optional)]
    pub avatar_url: Option<String>,
    pub created_at: Timestamp,
}

/// A named group of people of one forge account. Switched on and off as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WatchedGroup {
    #[ts(type = "number")]
    pub id: i64,
    #[ts(type = "number")]
    pub account_id: i64,
    pub name: String,
    pub enabled: bool,
    pub created_at: Timestamp,
    pub people: Vec<WatchedPerson>,
}

/// Answer of `GET /api/people/groups`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WatchedGroupsReply {
    pub groups: Vec<WatchedGroup>,
}

/// Body of `POST /api/people/groups`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewWatchedGroupInput {
    #[ts(type = "number")]
    pub account_id: i64,
    pub name: String,
}

/// Body of `PATCH /api/people/groups/{id}`: only the fields that are set change.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PatchWatchedGroupInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub enabled: Option<bool>,
}

/// Body of `POST /api/people/groups/{id}/people`: one of `userId` (Bitbucket UUID or
/// `account_id`, as pasted or taken from a PR author) or `login` (GitHub login).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AddWatchedPersonInput {
    #[serde(default)]
    #[ts(optional)]
    pub user_id: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub login: Option<String>,
}

/// A person the forge knows: the answer of a member search or of the add check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PersonCandidate {
    pub user_id: String,
    pub login: String,
    #[ts(optional)]
    pub display_name: Option<String>,
    #[ts(optional)]
    pub avatar_url: Option<String>,
}

/// Answer of `GET /api/people/bitbucket/members`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PersonCandidatesReply {
    pub members: Vec<PersonCandidate>,
}

/// Longest group name, in characters.
pub const MAX_GROUP_NAME_CHARS: usize = 40;

/// Trim and validate a group name (1-40 characters, no control characters).
pub fn normalize_group_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let n = name.chars().count();
    if n == 0 {
        return Err("a group name cannot be empty".to_owned());
    }
    if n > MAX_GROUP_NAME_CHARS {
        return Err(format!(
            "a group name is at most {MAX_GROUP_NAME_CHARS} characters"
        ));
    }
    if name.chars().any(char::is_control) {
        return Err("a group name cannot contain control characters".to_owned());
    }
    Ok(name.to_owned())
}

/// A person to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWatchedPerson {
    pub user_id: String,
    pub login: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
}

/// Result of renaming or switching a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateGroupOutcome {
    Missing,
    /// The new name belongs to another group of the account.
    NameTaken,
    Done,
}

/// Result of adding a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddPersonOutcome {
    NoGroup,
    /// The group already holds this person.
    Exists,
    Added(WatchedPerson),
}

/// A person of an enabled group, as sync needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnabledPerson {
    pub group: String,
    pub person: WatchedPerson,
}

fn person_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<WatchedPerson> {
    Ok(WatchedPerson {
        id: r.get(0)?,
        group_id: r.get(1)?,
        user_id: r.get(2)?,
        login: r.get(3)?,
        display_name: r.get(4)?,
        avatar_url: r.get(5)?,
        created_at: ts_col(r, 6)?,
    })
}

const PERSON_COLS: &str = "id, group_id, user_id, login, display_name, avatar_url, created_at";

impl Db {
    /// New group; `None` when the account already has a group with this name.
    pub async fn create_watched_group(
        &self,
        account_id: i64,
        name: &str,
        now: Timestamp,
    ) -> DbResult<Option<WatchedGroup>> {
        let name = name.to_owned();
        self.write(move |c| {
            let n = c.execute(
                "INSERT OR IGNORE INTO watched_group (account_id, name, enabled, created_at) \
                 VALUES (?1, ?2, 1, ?3)",
                params![account_id, name, ts_text(&now)],
            )?;
            if n == 0 {
                return Ok(None);
            }
            Ok(Some(WatchedGroup {
                id: c.last_insert_rowid(),
                account_id,
                name,
                enabled: true,
                created_at: now,
                people: Vec::new(),
            }))
        })
        .await
    }

    /// Groups of one account (or of all accounts) with their people, groups by name.
    pub async fn list_watched_groups(
        &self,
        account_id: Option<i64>,
    ) -> DbResult<Vec<WatchedGroup>> {
        self.read(move |c| {
            let mut groups: Vec<WatchedGroup> = {
                let mut st = c.prepare(
                    "SELECT id, account_id, name, enabled, created_at FROM watched_group \
                     WHERE (?1 IS NULL OR account_id = ?1) \
                     ORDER BY account_id, name COLLATE NOCASE, id",
                )?;
                st.query_map([account_id], |r| {
                    Ok(WatchedGroup {
                        id: r.get(0)?,
                        account_id: r.get(1)?,
                        name: r.get(2)?,
                        enabled: r.get(3)?,
                        created_at: ts_col(r, 4)?,
                        people: Vec::new(),
                    })
                })?
                .collect::<rusqlite::Result<_>>()?
            };
            let mut st = c.prepare(&format!(
                "SELECT {PERSON_COLS} FROM watched_author ORDER BY created_at, id"
            ))?;
            for p in st.query_map([], person_row)? {
                let p = p?;
                if let Some(g) = groups.iter_mut().find(|g| g.id == p.group_id) {
                    g.people.push(p);
                }
            }
            Ok(groups)
        })
        .await
    }

    /// The account a group belongs to.
    pub async fn watched_group_account(&self, group_id: i64) -> DbResult<Option<i64>> {
        self.read(move |c| {
            c.query_row(
                "SELECT account_id FROM watched_group WHERE id = ?1",
                [group_id],
                |r| r.get(0),
            )
            .optional()
        })
        .await
    }

    /// Rename and/or switch a group.
    pub async fn update_watched_group(
        &self,
        id: i64,
        name: Option<String>,
        enabled: Option<bool>,
    ) -> DbResult<UpdateGroupOutcome> {
        self.write(move |c| {
            let tx = c.transaction()?;
            let account: Option<i64> = tx
                .query_row(
                    "SELECT account_id FROM watched_group WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(account) = account else {
                return Ok(UpdateGroupOutcome::Missing);
            };
            if let Some(name) = &name {
                let taken: bool = tx.query_row(
                    "SELECT EXISTS (SELECT 1 FROM watched_group \
                     WHERE account_id = ?1 AND name = ?2 AND id <> ?3)",
                    params![account, name, id],
                    |r| r.get(0),
                )?;
                if taken {
                    return Ok(UpdateGroupOutcome::NameTaken);
                }
                tx.execute(
                    "UPDATE watched_group SET name = ?2 WHERE id = ?1",
                    params![id, name],
                )?;
            }
            if let Some(enabled) = enabled {
                tx.execute(
                    "UPDATE watched_group SET enabled = ?2 WHERE id = ?1",
                    params![id, enabled],
                )?;
            }
            tx.commit()?;
            Ok(UpdateGroupOutcome::Done)
        })
        .await
    }

    /// Delete a group; its people go with it.
    pub async fn delete_watched_group(&self, id: i64) -> DbResult<bool> {
        self.write(move |c| Ok(c.execute("DELETE FROM watched_group WHERE id = ?1", [id])? > 0))
            .await
    }

    pub async fn add_watched_person(
        &self,
        group_id: i64,
        person: NewWatchedPerson,
        now: Timestamp,
    ) -> DbResult<AddPersonOutcome> {
        self.write(move |c| {
            let tx = c.transaction()?;
            let has_group: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM watched_group WHERE id = ?1)",
                [group_id],
                |r| r.get(0),
            )?;
            if !has_group {
                return Ok(AddPersonOutcome::NoGroup);
            }
            let n = tx.execute(
                "INSERT OR IGNORE INTO watched_author \
                 (group_id, user_id, login, display_name, avatar_url, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    group_id,
                    person.user_id,
                    person.login,
                    person.display_name,
                    person.avatar_url,
                    ts_text(&now)
                ],
            )?;
            if n == 0 {
                return Ok(AddPersonOutcome::Exists);
            }
            let id = tx.last_insert_rowid();
            tx.commit()?;
            Ok(AddPersonOutcome::Added(WatchedPerson {
                id,
                group_id,
                user_id: person.user_id,
                login: person.login,
                display_name: person.display_name,
                avatar_url: person.avatar_url,
                created_at: now,
            }))
        })
        .await
    }

    pub async fn remove_watched_person(&self, group_id: i64, person_id: i64) -> DbResult<bool> {
        self.write(move |c| {
            Ok(c.execute(
                "DELETE FROM watched_author WHERE id = ?2 AND group_id = ?1",
                params![group_id, person_id],
            )? > 0)
        })
        .await
    }

    /// People of the enabled groups of one account, one entry per (group, person).
    pub async fn list_enabled_people(&self, account_id: i64) -> DbResult<Vec<EnabledPerson>> {
        self.read(move |c| {
            let mut st = c.prepare(
                "SELECT g.name, a.id, a.group_id, a.user_id, a.login, a.display_name, \
                        a.avatar_url, a.created_at \
                 FROM watched_author a JOIN watched_group g ON g.id = a.group_id \
                 WHERE g.account_id = ?1 AND g.enabled = 1 \
                 ORDER BY g.name COLLATE NOCASE, a.id",
            )?;
            st.query_map([account_id], |r| {
                Ok(EnabledPerson {
                    group: r.get(0)?,
                    person: WatchedPerson {
                        id: r.get(1)?,
                        group_id: r.get(2)?,
                        user_id: r.get(3)?,
                        login: r.get(4)?,
                        display_name: r.get(5)?,
                        avatar_url: r.get(6)?,
                        created_at: ts_col(r, 7)?,
                    },
                })
            })?
            .collect()
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NewAccount;

    fn now() -> Timestamp {
        "2026-12-11T10:00:00Z".parse().unwrap()
    }

    async fn db_with_account(login: &str) -> (Db, i64) {
        let db = Db::open_in_memory().await.unwrap();
        let id = db
            .insert_account(NewAccount {
                forge: "bitbucket".into(),
                host: "bitbucket.org".into(),
                login: login.into(),
                user_id: "u".into(),
                token_kind: "apiToken".into(),
                keychain_ref: format!("bb/{login}"),
                created_at: now(),
            })
            .await
            .unwrap();
        (db, id)
    }

    fn person(uuid: &str) -> NewWatchedPerson {
        NewWatchedPerson {
            user_id: uuid.into(),
            login: format!("acc-{uuid}"),
            display_name: Some("Ann".into()),
            avatar_url: None,
        }
    }

    #[test]
    fn group_names_are_trimmed_and_checked() {
        assert_eq!(normalize_group_name("  Team A ").unwrap(), "Team A");
        assert!(normalize_group_name("  ").is_err());
        assert!(normalize_group_name(&"x".repeat(41)).is_err());
        assert!(normalize_group_name("a\nb").is_err());
    }

    #[tokio::test]
    async fn groups_and_people_round_trip() {
        let (db, acc) = db_with_account("a").await;
        let g = db
            .create_watched_group(acc, "Team A", now())
            .await
            .unwrap()
            .unwrap();
        assert!(g.enabled);
        // Same name in the same account: refused.
        assert!(
            db.create_watched_group(acc, "Team A", now())
                .await
                .unwrap()
                .is_none()
        );
        let AddPersonOutcome::Added(p) = db
            .add_watched_person(g.id, person("{1}"), now())
            .await
            .unwrap()
        else {
            panic!("added")
        };
        assert_eq!(p.group_id, g.id);
        assert_eq!(
            db.add_watched_person(g.id, person("{1}"), now())
                .await
                .unwrap(),
            AddPersonOutcome::Exists
        );
        assert_eq!(
            db.add_watched_person(999, person("{1}"), now())
                .await
                .unwrap(),
            AddPersonOutcome::NoGroup
        );
        let groups = db.list_watched_groups(Some(acc)).await.unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].people, vec![p.clone()]);
        assert_eq!(db.watched_group_account(g.id).await.unwrap(), Some(acc));

        // Rename, switch off: no enabled people left.
        assert_eq!(
            db.update_watched_group(g.id, Some("Team B".into()), Some(false))
                .await
                .unwrap(),
            UpdateGroupOutcome::Done
        );
        assert!(db.list_enabled_people(acc).await.unwrap().is_empty());
        db.update_watched_group(g.id, None, Some(true))
            .await
            .unwrap();
        let enabled = db.list_enabled_people(acc).await.unwrap();
        assert_eq!(enabled.len(), 1);
        assert_eq!(enabled[0].group, "Team B");

        assert!(!db.remove_watched_person(g.id + 1, p.id).await.unwrap());
        assert!(db.remove_watched_person(g.id, p.id).await.unwrap());
        assert!(
            db.list_watched_groups(None).await.unwrap()[0]
                .people
                .is_empty()
        );
    }

    #[tokio::test]
    async fn rename_to_a_taken_name_is_refused_and_names_are_per_account() {
        let (db, a1) = db_with_account("a").await;
        let a2 = db
            .insert_account(NewAccount {
                forge: "github".into(),
                host: "github.com".into(),
                login: "b".into(),
                user_id: "2".into(),
                token_kind: "classic".into(),
                keychain_ref: "gh/b".into(),
                created_at: now(),
            })
            .await
            .unwrap();
        let g1 = db
            .create_watched_group(a1, "One", now())
            .await
            .unwrap()
            .unwrap();
        db.create_watched_group(a1, "Two", now()).await.unwrap();
        // The same name in another account is fine.
        assert!(
            db.create_watched_group(a2, "One", now())
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            db.update_watched_group(g1.id, Some("Two".into()), None)
                .await
                .unwrap(),
            UpdateGroupOutcome::NameTaken
        );
        assert_eq!(
            db.update_watched_group(999, None, Some(true))
                .await
                .unwrap(),
            UpdateGroupOutcome::Missing
        );
        assert_eq!(db.list_watched_groups(None).await.unwrap().len(), 3);
        assert_eq!(db.list_watched_groups(Some(a2)).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn deleting_a_group_or_an_account_removes_its_people() {
        let (db, acc) = db_with_account("a").await;
        let g1 = db
            .create_watched_group(acc, "One", now())
            .await
            .unwrap()
            .unwrap();
        let g2 = db
            .create_watched_group(acc, "Two", now())
            .await
            .unwrap()
            .unwrap();
        // The same person may sit in two groups.
        for g in [g1.id, g2.id] {
            db.add_watched_person(g, person("{1}"), now())
                .await
                .unwrap();
        }
        assert_eq!(db.list_enabled_people(acc).await.unwrap().len(), 2);
        assert!(db.delete_watched_group(g1.id).await.unwrap());
        assert!(!db.delete_watched_group(g1.id).await.unwrap());
        assert_eq!(db.list_enabled_people(acc).await.unwrap().len(), 1);
        // Deleting the account cascades to groups and people.
        assert!(db.delete_account(acc).await.unwrap());
        assert!(db.list_watched_groups(None).await.unwrap().is_empty());
        let left: i64 = db
            .read(|c| c.query_row("SELECT COUNT(*) FROM watched_author", [], |r| r.get(0)))
            .await
            .unwrap();
        assert_eq!(left, 0);
    }
}

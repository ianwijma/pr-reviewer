//! Watched people (M6b, decisions 152-168): groups per forge account and the people in them.
//! Pure local state plus two forge checks (add a person, search Bitbucket members). The inbox
//! reads the enabled groups at sync time (`sync.rs`).

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use jiff::Timestamp;
use prr_core::db::Account;
use prr_core::model::{
    AddWatchedPersonInput, Forge, NewWatchedGroupInput, PatchWatchedGroupInput,
    PersonCandidatesReply, WatchedGroup, WatchedGroupsReply, WatchedPerson, normalize_group_name,
};
use prr_core::people::{AddPersonOutcome, NewWatchedPerson, UpdateGroupOutcome};
use prr_forge::{ForgeAdapter, ForgeError};
use serde::Deserialize;
use std::sync::Arc;

use crate::api::{ApiError, ApiResult, find_account};
use crate::factory::parse_forge;
use crate::state::AppState;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/people/groups", get(list_groups).post(create_group))
        .route(
            "/api/people/groups/{id}",
            patch(patch_group).delete(delete_group),
        )
        .route("/api/people/groups/{id}/people", post(add_person))
        .route(
            "/api/people/groups/{id}/people/{person_id}",
            delete(remove_person),
        )
        .route("/api/people/bitbucket/members", get(bitbucket_members))
}

fn no_group() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "notFound", "no such group")
}

fn no_such_user() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "notFound", "no such user")
}

async fn account_by_id(st: &AppState, id: i64) -> ApiResult<Account> {
    st.db
        .list_accounts()
        .await?
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "notFound", "no such account"))
}

fn adapter_of(st: &AppState, account: &Account) -> ApiResult<Arc<dyn ForgeAdapter>> {
    Ok(st.adapters.for_account(st.secrets.as_ref(), account)?)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GroupsQuery {
    /// Only this account's groups. Without it, every connected account's.
    #[serde(default)]
    account_id: Option<i64>,
}

/// `GET /api/people/groups[?accountId=]`
async fn list_groups(
    State(st): State<AppState>,
    Query(q): Query<GroupsQuery>,
) -> ApiResult<Json<WatchedGroupsReply>> {
    Ok(Json(WatchedGroupsReply {
        groups: st.db.list_watched_groups(q.account_id).await?,
    }))
}

/// `POST /api/people/groups` `{accountId, name}`: a new group, switched on.
async fn create_group(
    State(st): State<AppState>,
    Json(input): Json<NewWatchedGroupInput>,
) -> ApiResult<Json<WatchedGroup>> {
    let name = normalize_group_name(&input.name).map_err(ApiError::bad_request)?;
    account_by_id(&st, input.account_id).await?;
    st.db
        .create_watched_group(input.account_id, &name, Timestamp::now())
        .await?
        .map(Json)
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::CONFLICT,
                "groupExists",
                "this account already has a group with that name",
            )
        })
}

/// `PATCH /api/people/groups/{id}` `{name?, enabled?}`: answers the group as stored.
async fn patch_group(
    State(st): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<PatchWatchedGroupInput>,
) -> ApiResult<Json<WatchedGroup>> {
    let name = match input.name.as_deref() {
        Some(n) => Some(normalize_group_name(n).map_err(ApiError::bad_request)?),
        None => None,
    };
    match st.db.update_watched_group(id, name, input.enabled).await? {
        UpdateGroupOutcome::Missing => return Err(no_group()),
        UpdateGroupOutcome::NameTaken => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "groupExists",
                "this account already has a group with that name",
            ));
        }
        UpdateGroupOutcome::Done => {}
    }
    st.sync.trigger();
    let group = st
        .db
        .list_watched_groups(None)
        .await?
        .into_iter()
        .find(|g| g.id == id)
        .ok_or_else(no_group)?;
    Ok(Json(group))
}

/// `DELETE /api/people/groups/{id}`: the group and its people.
async fn delete_group(State(st): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    if !st.db.delete_watched_group(id).await? {
        return Err(no_group());
    }
    st.sync.trigger();
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/people/groups/{id}/people` `{userId?|login?}`: checks the person with the forge
/// (Bitbucket: UUID or `account_id`; GitHub: `user(login:)`), then stores them.
async fn add_person(
    State(st): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<AddWatchedPersonInput>,
) -> ApiResult<Json<WatchedPerson>> {
    let key = input
        .user_id
        .as_deref()
        .or(input.login.as_deref())
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| ApiError::bad_request("give a userId or a login"))?;
    let account_id = st
        .db
        .watched_group_account(id)
        .await?
        .ok_or_else(no_group)?;
    let account = account_by_id(&st, account_id).await?;
    let adapter = adapter_of(&st, &account)?;
    let found = match adapter.resolve_person(key).await {
        Ok(p) => p,
        Err(ForgeError::NotFound) => return Err(no_such_user()),
        Err(e) => return Err(e.into()),
    };
    let outcome = st
        .db
        .add_watched_person(
            id,
            NewWatchedPerson {
                user_id: found.user_id,
                login: found.login,
                display_name: found.display_name,
                avatar_url: found.avatar_url,
            },
            Timestamp::now(),
        )
        .await?;
    match outcome {
        AddPersonOutcome::NoGroup => Err(no_group()),
        AddPersonOutcome::Exists => Err(ApiError::new(
            StatusCode::CONFLICT,
            "personExists",
            "this person is already in the group",
        )),
        AddPersonOutcome::Added(p) => {
            st.sync.trigger();
            Ok(Json(p))
        }
    }
}

/// `DELETE /api/people/groups/{id}/people/{person_id}`
async fn remove_person(
    State(st): State<AppState>,
    Path((id, person_id)): Path<(i64, i64)>,
) -> ApiResult<StatusCode> {
    if !st.db.remove_watched_person(id, person_id).await? {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "notFound",
            "no such person in this group",
        ));
    }
    st.sync.trigger();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MembersQuery {
    /// The Bitbucket account; without it the connected Bitbucket account.
    #[serde(default)]
    account_id: Option<i64>,
    workspace: String,
    #[serde(default)]
    q: String,
}

/// `GET /api/people/bitbucket/members?accountId&workspace&q`: workspace members whose name
/// contains `q`. The member list is cached in memory for an hour (decision 166).
async fn bitbucket_members(
    State(st): State<AppState>,
    Query(q): Query<MembersQuery>,
) -> ApiResult<Json<PersonCandidatesReply>> {
    let workspace = q.workspace.trim();
    if workspace.is_empty() {
        return Err(ApiError::bad_request("give a workspace"));
    }
    let account = match q.account_id {
        Some(id) => account_by_id(&st, id).await?,
        None => find_account(&st, Forge::Bitbucket)
            .await?
            .ok_or_else(|| ApiError::bad_request("no Bitbucket account connected"))?,
    };
    if parse_forge(&account.forge) != Some(Forge::Bitbucket) {
        return Err(ApiError::bad_request("not a Bitbucket account"));
    }
    let adapter = adapter_of(&st, &account)?;
    let members = match adapter.search_people(workspace, &q.q).await {
        Ok(m) => m,
        Err(ForgeError::NotFound) => {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "notFound",
                "no such workspace",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    Ok(Json(PersonCandidatesReply { members }))
}

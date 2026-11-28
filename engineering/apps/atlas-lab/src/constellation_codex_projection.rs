//! Bounded Codex App Server list contract. Synthetic qualification only: this
//! module opens no transport and cannot authenticate a store or an account.
use super::constellation_chat_selection::{ChatMetadata, SourceId, SourceSnapshot};
use serde::{Deserialize, Deserializer, de::IgnoredAny};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_PAGE: usize = 50;
const MAX_PAGES: usize = 8;
pub(super) const MAX_FRAME: usize = 512 * 1024;
const MAX_CURSOR: usize = 4096;
pub(super) const SOURCE_KINDS: [&str; 3] = ["cli", "vscode", "appServer"];
// This prefix is reserved for this projection on a future shared connection.
// Allocate from one process-wide sequence, not the per-observation page count.
const REQUEST_NAMESPACE: &str = "athena:constellation:thread-list:";
static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionError {
    UnsupportedScope,
    WrongOrigin,
    AlreadyComplete,
    RequestOutstanding,
    NoRequestOutstanding,
    UnexpectedReply,
    RequestIdExhausted,
    InvalidFrame,
    ProviderRejected,
    InvalidRow,
    DuplicateId,
    RepeatedCursor,
    LimitExceeded,
    Incomplete,
}

pub(super) fn next_request_id(namespace: &str) -> Result<String, ProjectionError> {
    // Relaxed ordering is sufficient: uniqueness comes from the process counter.
    let sequence = NEXT_REQUEST
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(1)
        })
        .map_err(|_| ProjectionError::RequestIdExhausted)?;
    Ok(format!("{namespace}{sequence}"))
}

#[derive(Deserialize)]
struct ListReply {
    id: String,
    result: Option<ListPage>,
    #[serde(default, deserialize_with = "field_present")]
    error: bool,
}
pub(super) fn field_present<'de, D: Deserializer<'de>>(decoder: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(decoder).map(|_| true)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListPage {
    data: Vec<ListRow>,
    next_cursor: RequiredCursor,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum RequiredCursor {
    End(()),
    Next(String),
}
#[derive(Deserialize)]
struct ListRow {
    id: String,
    source: String,
    name: Option<String>,
}

/// Construct only after the caller matches both fields against its supported,
/// version-specific generated protocol. Not a remote capability claim.
pub struct ScopedListSupport {
    current_account_only: bool,
    state_db_only: bool,
}
impl ScopedListSupport {
    pub fn from_generated_protocol(
        current_account_only: bool,
        state_db_only: bool,
    ) -> Result<Self, ProjectionError> {
        if !(current_account_only && state_db_only) {
            return Err(ProjectionError::UnsupportedScope);
        }
        Ok(Self {
            current_account_only,
            state_db_only,
        })
    }
}

/// One observation bound to an independently supplied source and connection
/// generation. The JSON-RPC response itself does not prove account ownership.
pub struct ProjectedList {
    origin: SourceId,
    generation: u64,
    support: ScopedListSupport,
    cursor: Option<String>,
    seen_cursors: BTreeSet<String>,
    ids: BTreeSet<String>,
    rows: Vec<ChatMetadata>,
    pages: usize,
    pending_request: Option<String>,
    complete: bool,
}
impl ProjectedList {
    pub fn new(origin: SourceId, generation: u64, support: ScopedListSupport) -> Self {
        Self {
            origin,
            generation,
            support,
            cursor: None,
            seen_cursors: BTreeSet::new(),
            ids: BTreeSet::new(),
            rows: Vec::new(),
            pages: 0,
            pending_request: None,
            complete: false,
        }
    }

    fn verify_origin(&self, origin: &SourceId, generation: u64) -> Result<(), ProjectionError> {
        if origin != &self.origin || generation != self.generation {
            return Err(ProjectionError::WrongOrigin);
        }
        Ok(())
    }

    /// Issue one request. A second issue cannot overwrite the pending ID.
    pub fn next_request(
        &mut self,
        origin: &SourceId,
        generation: u64,
    ) -> Result<Value, ProjectionError> {
        self.verify_origin(origin, generation)?;
        if self.complete {
            return Err(ProjectionError::AlreadyComplete);
        }
        if self.pending_request.is_some() {
            return Err(ProjectionError::RequestOutstanding);
        }
        let id = next_request_id(REQUEST_NAMESPACE)?;
        let request = json!({
            "id": id,
            "method": "thread/list",
            "params": {
                "currentAccountOnly": self.support.current_account_only,
                "useStateDbOnly": self.support.state_db_only,
                "sourceKinds": SOURCE_KINDS,
                "archived": false,
                "sortKey": "updated_at",
                "sortDirection": "desc",
                "limit": MAX_PAGE,
                "cursor": self.cursor
            }
        });
        self.pending_request = Some(id);
        Ok(request)
    }

    /// Consume the state so errors cannot leave a partially admitted page or
    /// allow the observation to resume after an origin/transport failure.
    pub fn accept(
        mut self,
        origin: &SourceId,
        generation: u64,
        frame: &[u8],
    ) -> Result<Self, ProjectionError> {
        self.verify_origin(origin, generation)?;
        if self.complete {
            return Err(ProjectionError::AlreadyComplete);
        }
        let expected = self
            .pending_request
            .take()
            .ok_or(ProjectionError::NoRequestOutstanding)?;
        if frame.len() > MAX_FRAME {
            return Err(ProjectionError::LimitExceeded);
        }
        // Typed decoding rejects duplicate authority fields and skips all
        // unrelated values (including previews, history and local paths).
        let rpc: ListReply =
            serde_json::from_slice(frame).map_err(|_| ProjectionError::InvalidFrame)?;
        if rpc.id != expected {
            return Err(ProjectionError::UnexpectedReply);
        }
        if rpc.error {
            return Err(ProjectionError::ProviderRejected);
        }
        let result = rpc.result.ok_or(ProjectionError::InvalidFrame)?;
        if result.data.len() > MAX_PAGE {
            return Err(ProjectionError::LimitExceeded);
        }
        let cursor = match result.next_cursor {
            RequiredCursor::End(()) => None,
            RequiredCursor::Next(s) if valid_text(&s, MAX_CURSOR) => Some(s),
            _ => return Err(ProjectionError::InvalidFrame),
        };
        if let Some(c) = &cursor {
            if !self.seen_cursors.insert(c.clone()) {
                return Err(ProjectionError::RepeatedCursor);
            }
            if self.pages + 1 >= MAX_PAGES {
                return Err(ProjectionError::LimitExceeded);
            }
        }
        for row in result.data {
            if !valid_text(&row.id, 256) || !SOURCE_KINDS.contains(&row.source.as_str()) {
                return Err(ProjectionError::InvalidRow);
            }
            let title = row.name.unwrap_or_else(|| "Untitled chat".into());
            if !valid_text(&title, 1024) {
                return Err(ProjectionError::InvalidRow);
            }
            if !self.ids.insert(row.id.clone()) {
                return Err(ProjectionError::DuplicateId);
            }
            self.rows.push(ChatMetadata { id: row.id, title });
        }
        self.pages += 1;
        self.complete = cursor.is_none();
        self.cursor = cursor;
        Ok(self)
    }

    pub fn finish(
        self,
        origin: &SourceId,
        generation: u64,
        sampled_at: u64,
        usable_until: u64,
    ) -> Result<SourceSnapshot, ProjectionError> {
        self.verify_origin(origin, generation)?;
        if !self.complete {
            return Err(ProjectionError::Incomplete);
        }
        SourceSnapshot::observed(self.origin, sampled_at, usable_until, self.rows)
            .map_err(|_| ProjectionError::InvalidFrame)
    }
}

fn valid_text(value: &str, cap: usize) -> bool {
    !value.is_empty()
        && value.len() <= cap
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

/// Native package smoke using generated-in-code rows, never provider data.
pub fn verify_synthetic_projection() -> Result<Value, ProjectionError> {
    use super::constellation_chat_selection::SourceKind;
    let owner = SourceId::new(
        SourceKind::NativeWorkspace,
        "codex",
        "fixture-a",
        "fixture",
        "device",
    )
    .ok_or(ProjectionError::InvalidFrame)?;
    let other = SourceId::new(
        SourceKind::NativeWorkspace,
        "codex",
        "fixture-b",
        "fixture",
        "device",
    )
    .ok_or(ProjectionError::InvalidFrame)?;
    let new_list = || {
        ScopedListSupport::from_generated_protocol(true, true)
            .map(|support| ProjectedList::new(owner.clone(), 2, support))
    };
    let mut abandoned = new_list()?;
    let old_request = abandoned.next_request(&owner, 2)?;
    let old_id = &old_request["id"];
    drop(abandoned);
    let mut list = new_list()?;
    let first = list.next_request(&owner, 2)?;
    let row = |id: &str| json!({"id":id,"source":"appServer","name":"same title","preview":"fixture-private"});
    let frame = |id: &Value, thread, cursor: Option<&str>| {
        serde_json::to_vec(&json!({"id":id,"result":{"data":[row(thread)],"nextCursor":cursor}}))
            .map_err(|_| ProjectionError::InvalidFrame)
    };
    let scope =
        first["params"]["currentAccountOnly"] == true && first["params"]["useStateDbOnly"] == true;
    let refused_second_issue =
        list.next_request(&owner, 2).err() == Some(ProjectionError::RequestOutstanding);
    let first_id = &first["id"];
    let mut list = list.accept(
        &owner,
        2,
        &frame(first_id, "chat-a", Some("opaque-fixture"))?,
    )?;
    let switched = list.next_request(&other, 2).err() == Some(ProjectionError::WrongOrigin);
    let next = list.next_request(&owner, 2)?;
    let next_id = &next["id"];
    let linked = next["params"]["cursor"] == "opaque-fixture" && first_id != next_id;
    let list = list.accept(&owner, 2, &frame(next_id, "chat-b", None)?)?;

    let unsolicited = new_list()?
        .accept(&owner, 2, &frame(old_id, "late", None)?)
        .err()
        == Some(ProjectionError::NoRequestOutstanding);
    let mut replacement = new_list()?;
    let replacement_request = replacement.next_request(&owner, 2)?;
    let late_reply = replacement
        .accept(&owner, 2, &frame(old_id, "late", None)?)
        .err()
        == Some(ProjectionError::UnexpectedReply);
    let correlated = refused_second_issue
        && unsolicited
        && late_reply
        && [old_id, first_id, next_id, &replacement_request["id"]]
            .into_iter()
            .all(|id| {
                id.as_str()
                    .is_some_and(|text| text.starts_with(REQUEST_NAMESPACE))
            });
    let snapshot = list.finish(&owner, 2, 10, 20)?;
    let handle = snapshot
        .select_by_id(&owner, "chat-b", 11)
        .map_err(|_| ProjectionError::InvalidRow)?;
    let row = snapshot
        .resolve(&handle, 11)
        .map_err(|_| ProjectionError::InvalidRow)?;
    if !(scope
        && switched
        && linked
        && correlated
        && row.id == "chat-b"
        && row.title == "same title")
    {
        return Err(ProjectionError::InvalidFrame);
    }
    Ok(json!({
        "evidence": "synthetic-local-only",
        "scoped_index_filters": scope,
        "cursor_binds_source": switched && linked,
        "same_connection_replies_correlated": correlated,
        "exact_id_selected": true,
        "transport_or_account_tested": false
    }))
}

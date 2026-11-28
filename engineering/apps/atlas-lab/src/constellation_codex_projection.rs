//! Bounded Codex App Server list contract. Synthetic qualification only: this
//! module opens no transport and cannot authenticate a store or an account.
use super::constellation_chat_selection::{ChatMetadata, SourceId, SourceSnapshot};
use serde::{Deserialize, Deserializer, de::IgnoredAny};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const MAX_PAGE: usize = 50;
const MAX_PAGES: usize = 8;
const MAX_FRAME: usize = 512 * 1024;
const MAX_CURSOR: usize = 4096;
const SOURCE_KINDS: [&str; 3] = ["cli", "vscode", "appServer"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionError {
    UnsupportedScope,
    WrongOrigin,
    AlreadyComplete,
    InvalidFrame,
    ProviderRejected,
    InvalidRow,
    DuplicateId,
    RepeatedCursor,
    LimitExceeded,
    Incomplete,
}

#[derive(Deserialize)]
struct ListReply {
    id: u64,
    result: Option<ListPage>,
    #[serde(default, deserialize_with = "field_present")]
    error: bool,
}
fn field_present<'de, D: Deserializer<'de>>(decoder: D) -> Result<bool, D::Error> {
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
            complete: false,
        }
    }

    fn verify_origin(&self, origin: &SourceId, generation: u64) -> Result<(), ProjectionError> {
        if origin != &self.origin || generation != self.generation {
            return Err(ProjectionError::WrongOrigin);
        }
        Ok(())
    }

    pub fn next_request(
        &self,
        origin: &SourceId,
        generation: u64,
    ) -> Result<Value, ProjectionError> {
        self.verify_origin(origin, generation)?;
        if self.complete {
            return Err(ProjectionError::AlreadyComplete);
        }
        Ok(json!({
            "id": self.pages + 1,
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
        }))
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
        if frame.len() > MAX_FRAME {
            return Err(ProjectionError::LimitExceeded);
        }
        // Typed decoding rejects duplicate authority fields and skips all
        // unrelated values (including previews, history and local paths).
        let rpc: ListReply =
            serde_json::from_slice(frame).map_err(|_| ProjectionError::InvalidFrame)?;
        if rpc.id != (self.pages + 1) as u64 {
            return Err(ProjectionError::InvalidFrame);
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
    let scoped = ScopedListSupport::from_generated_protocol(true, true)?;
    let list = ProjectedList::new(owner.clone(), 2, scoped);
    let first = list.next_request(&owner, 2)?;
    let row = |id: &str| json!({"id":id,"source":"appServer","name":"same title","preview":"fixture-private"});
    let frame = |id, thread, cursor: Option<&str>| {
        serde_json::to_vec(&json!({"id":id,"result":{"data":[row(thread)],"nextCursor":cursor}}))
            .map_err(|_| ProjectionError::InvalidFrame)
    };
    let scope =
        first["params"]["currentAccountOnly"] == true && first["params"]["useStateDbOnly"] == true;
    let list = list.accept(&owner, 2, &frame(1, "chat-a", Some("opaque-fixture"))?)?;
    let switched = list.next_request(&other, 2).err() == Some(ProjectionError::WrongOrigin);
    let next = list.next_request(&owner, 2)?;
    let linked = next["params"]["cursor"] == "opaque-fixture" && next["id"] == 2;
    let list = list.accept(&owner, 2, &frame(2, "chat-b", None)?)?;
    let snapshot = list.finish(&owner, 2, 10, 20)?;
    let handle = snapshot
        .select_by_id(&owner, "chat-b", 11)
        .map_err(|_| ProjectionError::InvalidRow)?;
    let row = snapshot
        .resolve(&handle, 11)
        .map_err(|_| ProjectionError::InvalidRow)?;
    if !(scope && switched && linked && row.id == "chat-b" && row.title == "same title") {
        return Err(ProjectionError::InvalidFrame);
    }
    Ok(json!({
        "evidence": "synthetic-local-only",
        "scoped_index_filters": scope,
        "cursor_binds_source": switched && linked,
        "exact_id_selected": true,
        "transport_or_account_tested": false
    }))
}

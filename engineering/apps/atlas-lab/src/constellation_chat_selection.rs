//! Resolve a read-only metadata selection against one source snapshot. This is
//! not an account connector: authorization and freshness must come
//! from a trusted adapter, never a legacy export or untrusted client.
use serde::Serialize;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceKind {
    ProviderAccount,
    NativeWorkspace,
}

#[derive(Clone, Eq, PartialEq)]
pub struct SourceId {
    kind: SourceKind,
    provider: String,
    account: String,
    workspace: String,
    device: String,
}

impl SourceId {
    pub fn new(
        kind: SourceKind,
        provider: &str,
        account: &str,
        workspace: &str,
        device: &str,
    ) -> Option<Self> {
        [provider, account, workspace, device]
            .into_iter()
            .all(valid_id)
            .then(|| Self {
                kind,
                provider: provider.into(),
                account: account.into(),
                workspace: workspace.into(),
                device: device.into(),
            })
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unavailable {
    Offline,
    Revoked,
    QuotaLimited,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionError {
    WrongSource,
    Unavailable(Unavailable),
    Stale,
    MissingExactChat,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvalidSnapshot {
    InvalidWindow,
    InvalidOrDuplicateChatId,
}

/// A handle captures the working pane's exact source and observation. It is
/// intentionally not serializable and carries no permission to use a chat.
pub struct ExactSelection {
    source: SourceId,
    observation: Arc<()>,
    chat_id: String,
}

pub struct ChatMetadata {
    pub id: String,
    pub title: String,
}

struct Observation {
    seal: Arc<()>,
    sampled_at: u64,
    usable_until: u64,
    chats: BTreeMap<String, ChatMetadata>,
}

pub struct SourceSnapshot {
    source: SourceId,
    view: Result<Observation, Unavailable>,
}

impl SourceSnapshot {
    /// Use a single monotonic clock. Every process-local snapshot mints a
    /// unique seal, including when its source, rows and timestamps repeat.
    pub fn observed(
        source: SourceId,
        sampled_at: u64,
        usable_until: u64,
        records: impl IntoIterator<Item = ChatMetadata>,
    ) -> Result<Self, InvalidSnapshot> {
        if sampled_at >= usable_until {
            return Err(InvalidSnapshot::InvalidWindow);
        }
        let mut chats = BTreeMap::new();
        for chat in records {
            if !valid_id(&chat.id) || chats.insert(chat.id.clone(), chat).is_some() {
                return Err(InvalidSnapshot::InvalidOrDuplicateChatId);
            }
        }
        Ok(Self {
            source,
            view: Ok(Observation {
                seal: Arc::new(()),
                sampled_at,
                usable_until,
                chats,
            }),
        })
    }

    pub fn unavailable(source: SourceId, reason: Unavailable) -> Self {
        Self {
            source,
            view: Err(reason),
        }
    }

    fn current(&self, source: &SourceId, now: u64) -> Result<&Observation, SelectionError> {
        if &self.source != source {
            return Err(SelectionError::WrongSource);
        }
        let view = self
            .view
            .as_ref()
            .map_err(|r| SelectionError::Unavailable(*r))?;
        if now < view.sampled_at || now >= view.usable_until {
            return Err(SelectionError::Stale);
        }
        Ok(view)
    }

    /// A confirmed observed empty list is distinct from denied or stale access.
    pub fn metadata_for(
        &self,
        source: &SourceId,
        now: u64,
    ) -> Result<impl Iterator<Item = &ChatMetadata>, SelectionError> {
        Ok(self.current(source, now)?.chats.values())
    }

    pub fn select_by_id(
        &self,
        source: &SourceId,
        exact_chat_id: &str,
        now: u64,
    ) -> Result<ExactSelection, SelectionError> {
        let view = self.current(source, now)?;
        let id = view
            .chats
            .get_key_value(exact_chat_id)
            .ok_or(SelectionError::MissingExactChat)?
            .0;
        Ok(ExactSelection {
            source: source.clone(),
            observation: Arc::clone(&view.seal),
            chat_id: id.clone(),
        })
    }

    /// Resolve immediately before read/display against the current snapshot,
    /// not a cached pane reference. Never try another account on a failure.
    pub fn resolve(
        &self,
        selected: &ExactSelection,
        now: u64,
    ) -> Result<&ChatMetadata, SelectionError> {
        let view = self.current(&selected.source, now)?;
        if !Arc::ptr_eq(&view.seal, &selected.observation) {
            return Err(SelectionError::Stale);
        }
        view.chats
            .get(&selected.chat_id)
            .ok_or(SelectionError::MissingExactChat)
    }
}

#[derive(Serialize)]
pub struct SelectionProof {
    evidence: &'static str,
    exact_source_and_chat: bool,
    unavailable_is_not_empty: bool,
    stale_selection_refused: bool,
    provider_or_local_client_ingress_tested: bool,
}

fn require(holds: bool) -> Result<(), &'static str> {
    if holds {
        Ok(())
    } else {
        Err("Synthetic chat selection proof failed")
    }
}

/// Run a redacted proof through the shipping native CLI without accepting IDs,
/// opening URLs, reading chat files, or connecting to any service.
pub fn verify_synthetic_selection() -> Result<SelectionProof, &'static str> {
    use SourceKind::{NativeWorkspace, ProviderAccount};
    let a = SourceId::new(ProviderAccount, "fixture-provider", "a", "work", "desk").unwrap();
    let other_account =
        SourceId::new(ProviderAccount, "fixture-provider", "b", "work", "desk").unwrap();
    let other_workspace =
        SourceId::new(ProviderAccount, "fixture-provider", "a", "other", "desk").unwrap();
    let other_device =
        SourceId::new(ProviderAccount, "fixture-provider", "a", "work", "laptop").unwrap();
    let other_provider =
        SourceId::new(ProviderAccount, "other-provider", "a", "work", "desk").unwrap();
    let local = SourceId::new(NativeWorkspace, "fixture-provider", "a", "work", "desk").unwrap();
    let row = |id: &str| ChatMetadata {
        id: id.into(),
        title: "Repeated title".into(),
    };
    let observed = |source: SourceId, id: &str| {
        SourceSnapshot::observed(source, 100, 150, [row(id)])
            .map_err(|_| "Invalid synthetic metadata fixture")
    };
    let first = SourceSnapshot::observed(a.clone(), 100, 150, [row("same-id"), row("second-id")])
        .map_err(|_| "Invalid synthetic metadata fixture")?;
    let a_token = first
        .select_by_id(&a, "same-id", 100)
        .map_err(|_| "Exact selection failed")?;
    let a_second = first
        .select_by_id(&a, "second-id", 100)
        .map_err(|_| "Exact selection failed")?;
    require(
        first
            .resolve(&a_token, 101)
            .is_ok_and(|m| m.id == "same-id"),
    )?;
    require(
        first
            .resolve(&a_second, 101)
            .is_ok_and(|m| m.id == "second-id"),
    )?;
    require(
        first
            .select_by_id(&a, "Repeated title", 101)
            .is_err_and(|e| e == SelectionError::MissingExactChat),
    )?;
    require(
        first
            .select_by_id(&a, "Same-id", 101)
            .is_err_and(|e| e == SelectionError::MissingExactChat),
    )?;

    for source in [
        other_account,
        other_workspace,
        other_device,
        other_provider,
        local,
    ] {
        let second = observed(source.clone(), "same-id")?;
        require(second.metadata_for(&source, 101).is_ok_and(|mut rows| {
            rows.next().is_some_and(|m| m.title == "Repeated title") && rows.next().is_none()
        }))?;
        require(second.metadata_for(&a, 101).err() == Some(SelectionError::WrongSource))?;
        require(second.resolve(&a_token, 101).err() == Some(SelectionError::WrongSource))?;
        let b_token = second
            .select_by_id(&source, "same-id", 101)
            .map_err(|_| "Exact selection failed")?;
        require(second.resolve(&b_token, 101).is_ok())?;
        require(first.resolve(&b_token, 101).err() == Some(SelectionError::WrongSource))?;
    }

    let truly_empty = SourceSnapshot::observed(a.clone(), 100, 150, [])
        .map_err(|_| "Invalid synthetic metadata fixture")?;
    require(
        truly_empty
            .metadata_for(&a, 101)
            .is_ok_and(|rows| rows.count() == 0),
    )?;
    for reason in [
        Unavailable::Offline,
        Unavailable::Revoked,
        Unavailable::QuotaLimited,
    ] {
        let disconnected = SourceSnapshot::unavailable(a.clone(), reason);
        require(
            disconnected.metadata_for(&a, 101).err() == Some(SelectionError::Unavailable(reason)),
        )?;
        require(
            disconnected.resolve(&a_token, 101).err() == Some(SelectionError::Unavailable(reason)),
        )?;
    }
    require(first.resolve(&a_token, 150).err() == Some(SelectionError::Stale))?;
    require(first.resolve(&a_token, 99).err() == Some(SelectionError::Stale))?;
    require(
        observed(a.clone(), "same-id")?.resolve(&a_token, 101).err() == Some(SelectionError::Stale),
    )?;
    require(
        SourceSnapshot::observed(a, 100, 150, [row("duplicate"), row("duplicate")]).err()
            == Some(InvalidSnapshot::InvalidOrDuplicateChatId),
    )?;
    Ok(SelectionProof {
        evidence: "synthetic-local-only",
        exact_source_and_chat: true,
        unavailable_is_not_empty: true,
        stale_selection_refused: true,
        provider_or_local_client_ingress_tested: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_title_source_bound_proof() {
        let receipt = verify_synthetic_selection().unwrap();
        assert_eq!(receipt.evidence, "synthetic-local-only");
        assert!(!receipt.provider_or_local_client_ingress_tested);
    }

    #[test]
    fn missing_identity_is_not_repaired_or_inferred() {
        for invalid in ["", " a", "a ", "a\n"] {
            assert!(
                SourceId::new(SourceKind::NativeWorkspace, "provider", invalid, "w", "d").is_none()
            );
        }
    }
}

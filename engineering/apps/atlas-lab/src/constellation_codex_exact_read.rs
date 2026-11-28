//! Revalidate an already selected, stored chat without loading turns or resuming.
//! The caller, not a provider response, supplies the trusted origin and current
//! observation. Only the fixed synthetic stdio harness calls this adapter today.
use super::{
    constellation_chat_selection::{ExactSelection, SelectionError, SourceId, SourceSnapshot},
    constellation_codex_projection::{
        MAX_FRAME, ProjectionError, SOURCE_KINDS, field_present, next_request_id,
    },
};
use serde::{Deserialize, de::IgnoredAny};
use serde_json::{Value, json};
use std::borrow::Cow;

pub(super) const NAMESPACE: &str = "athena:constellation:thread-read:";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReadError {
    Selection(SelectionError),
    Projection(ProjectionError),
    WrongThread,
    UnsupportedThread,
}

#[derive(Deserialize)]
struct Reply<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(borrow)]
    result: Option<ReadResult<'a>>,
    #[serde(default, deserialize_with = "field_present")]
    error: bool,
}

#[derive(Deserialize)]
struct ReadResult<'a> {
    #[serde(borrow)]
    thread: ThreadSummary<'a>,
}

#[derive(Deserialize)]
struct ThreadSummary<'a> {
    #[serde(borrow)]
    id: Cow<'a, str>,
    #[serde(borrow)]
    source: Cow<'a, str>,
    ephemeral: bool,
    // Require the exact metadata-only shape. No transcript allocation or use.
    #[serde(rename = "turns")]
    _empty_turns: [IgnoredAny; 0],
}

pub(super) struct PendingRead<'a> {
    selection: &'a ExactSelection,
    origin: &'a SourceId,
    generation: u64,
    request_id: String,
}

impl<'a> PendingRead<'a> {
    pub(super) fn issue(
        selection: &'a ExactSelection,
        origin: &'a SourceId,
        generation: u64,
        snapshot: &SourceSnapshot,
        now: u64,
    ) -> Result<(Self, Value), ReadError> {
        // Also confirm that the live connection's declared origin owns this snapshot.
        let _scoped_rows = snapshot
            .metadata_for(origin, now)
            .map_err(ReadError::Selection)?;
        let exact = snapshot
            .resolve(selection, now)
            .map_err(ReadError::Selection)?;
        let request_id = next_request_id(NAMESPACE).map_err(ReadError::Projection)?;
        let request = json!({
            "id": request_id,
            "method": "thread/read",
            "params": {"threadId": exact.id, "includeTurns": false}
        });
        Ok((
            Self {
                selection,
                origin,
                generation,
                request_id,
            },
            request,
        ))
    }

    /// Consume one pending request even if admission fails. The caller cannot
    /// replay a result or recover by looking up another account or chat.
    pub(super) fn accept(
        self,
        origin: &SourceId,
        generation: u64,
        snapshot: &SourceSnapshot,
        now: u64,
        frame: &[u8],
    ) -> Result<(), ReadError> {
        use ProjectionError::*;
        if origin != self.origin || generation != self.generation {
            return Err(ReadError::Projection(WrongOrigin));
        }
        let exact = snapshot
            .resolve(self.selection, now)
            .map_err(ReadError::Selection)?;
        if frame.len() > MAX_FRAME {
            return Err(ReadError::Projection(LimitExceeded));
        }
        let reply: Reply =
            serde_json::from_slice(frame).map_err(|_| ReadError::Projection(InvalidFrame))?;
        if reply.id != self.request_id {
            return Err(ReadError::Projection(UnexpectedReply));
        }
        if reply.error {
            return Err(ReadError::Projection(ProviderRejected));
        }
        let summary = reply
            .result
            .ok_or(ReadError::Projection(InvalidFrame))?
            .thread;
        if summary.id != exact.id {
            return Err(ReadError::WrongThread);
        }
        if summary.ephemeral || !SOURCE_KINDS.contains(&summary.source.as_ref()) {
            return Err(ReadError::UnsupportedThread);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constellation_chat_selection::{ChatMetadata, SourceKind, Unavailable};

    fn origin(account: &str) -> SourceId {
        SourceId::new(
            SourceKind::NativeWorkspace,
            "codex",
            account,
            "local",
            "device",
        )
        .unwrap()
    }

    fn snapshot(own: &SourceId) -> SourceSnapshot {
        SourceSnapshot::observed(
            own.clone(),
            10,
            20,
            ["left", "right"].into_iter().map(|id| ChatMetadata {
                id: id.into(),
                title: "Same title".into(),
            }),
        )
        .unwrap()
    }

    fn result(id: &Value, thread: Value) -> Vec<u8> {
        json!({"id":id,"result":{"thread":thread}})
            .to_string()
            .into_bytes()
    }

    fn thread(id: &str) -> Value {
        json!({"id":id,"source":"appServer","ephemeral":false,"name":"Same title","turns":[],
            "preview":"not retained","cwd":"not retained"})
    }

    #[test]
    fn sends_only_exact_selected_id_without_turns() {
        let own = origin("first");
        let current = snapshot(&own);
        let chosen = current.select_by_id(&own, "right", 11).unwrap();
        let (pending, request) = PendingRead::issue(&chosen, &own, 1, &current, 11).unwrap();
        assert_eq!(request["method"], "thread/read");
        assert_eq!(
            request["params"],
            json!({"threadId":"right","includeTurns":false})
        );
        assert!(
            pending
                .accept(
                    &own,
                    1,
                    &current,
                    12,
                    &result(&request["id"], thread("right"))
                )
                .is_ok()
        );
    }

    #[test]
    fn fails_closed_on_snapshot_change_age_revocation_or_account_and_device_switch() {
        let own = origin("first");
        let other = origin("other");
        let other_device = SourceId::new(
            SourceKind::NativeWorkspace,
            "codex",
            "first",
            "local",
            "other-device",
        )
        .unwrap();
        let current = snapshot(&own);
        let renewed = snapshot(&own);
        let revoked = SourceSnapshot::unavailable(own.clone(), Unavailable::Revoked);
        let chosen = current.select_by_id(&own, "right", 11).unwrap();
        let cases = [
            (
                &own,
                1,
                &renewed,
                12,
                ReadError::Selection(SelectionError::Stale),
            ),
            (
                &own,
                1,
                &current,
                20,
                ReadError::Selection(SelectionError::Stale),
            ),
            (
                &own,
                1,
                &revoked,
                12,
                ReadError::Selection(SelectionError::Unavailable(Unavailable::Revoked)),
            ),
            (
                &other,
                1,
                &current,
                12,
                ReadError::Projection(ProjectionError::WrongOrigin),
            ),
            (
                &other_device,
                1,
                &current,
                12,
                ReadError::Projection(ProjectionError::WrongOrigin),
            ),
            (
                &own,
                2,
                &current,
                12,
                ReadError::Projection(ProjectionError::WrongOrigin),
            ),
        ];
        for (source, generation, snapshot, now, error) in cases {
            let (pending, request) = PendingRead::issue(&chosen, &own, 1, &current, 11).unwrap();
            assert_eq!(
                pending.accept(
                    source,
                    generation,
                    snapshot,
                    now,
                    &result(&request["id"], thread("right"))
                ),
                Err(error)
            );
        }
        assert!(PendingRead::issue(&chosen, &other, 1, &current, 11).is_err());
        assert!(PendingRead::issue(&chosen, &own, 1, &current, 20).is_err());
    }

    #[test]
    fn rejects_late_reply_and_same_title_wrong_thread() {
        let own = origin("first");
        let current = snapshot(&own);
        let chosen = current.select_by_id(&own, "right", 11).unwrap();
        let (_, earlier) = PendingRead::issue(&chosen, &own, 1, &current, 11).unwrap();
        let (pending, current_request) =
            PendingRead::issue(&chosen, &own, 1, &current, 11).unwrap();
        assert_ne!(earlier["id"], current_request["id"]);
        assert_eq!(
            pending.accept(
                &own,
                1,
                &current,
                12,
                &result(&earlier["id"], thread("right"))
            ),
            Err(ReadError::Projection(ProjectionError::UnexpectedReply))
        );
        let (pending, request) = PendingRead::issue(&chosen, &own, 1, &current, 11).unwrap();
        assert_eq!(
            pending.accept(
                &own,
                1,
                &current,
                12,
                &result(&request["id"], thread("left"))
            ),
            Err(ReadError::WrongThread)
        );
    }

    #[test]
    fn rejects_turns_duplicate_authority_fields_and_unexpected_ephemeral_threads() {
        let own = origin("first");
        let current = snapshot(&own);
        let chosen = current.select_by_id(&own, "right", 11).unwrap();
        let mut included = thread("right");
        included["turns"] = json!([{"preview":"not admitted"}]);
        let mut missing = thread("right");
        missing.as_object_mut().unwrap().remove("turns");
        let mut ephemeral = thread("right");
        ephemeral["ephemeral"] = json!(true);
        let mut unknown = thread("right");
        unknown["source"] = json!("other");
        for invalid in [included, missing, ephemeral, unknown] {
            let (pending, request) = PendingRead::issue(&chosen, &own, 1, &current, 11).unwrap();
            assert!(
                pending
                    .accept(&own, 1, &current, 12, &result(&request["id"], invalid))
                    .is_err()
            );
        }
        let (pending, request) = PendingRead::issue(&chosen, &own, 1, &current, 11).unwrap();
        let frame = format!(
            r#"{{"id":{},"result":{{"thread":{{"id":"left","id":"right","source":"appServer","ephemeral":false,"turns":[]}}}}}}"#,
            request["id"]
        );
        assert_eq!(
            pending.accept(&own, 1, &current, 12, frame.as_bytes()),
            Err(ReadError::Projection(ProjectionError::InvalidFrame))
        );
        let (pending, _) = PendingRead::issue(&chosen, &own, 1, &current, 11).unwrap();
        assert_eq!(
            pending.accept(&own, 1, &current, 12, &vec![0; MAX_FRAME + 1]),
            Err(ReadError::Projection(ProjectionError::LimitExceeded))
        );
    }
}

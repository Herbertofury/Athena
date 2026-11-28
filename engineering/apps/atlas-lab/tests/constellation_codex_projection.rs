use atlas_lab::constellation_chat_selection::{SourceId, SourceKind};
use atlas_lab::constellation_codex_projection::{
    ProjectedList, ProjectionError, ScopedListSupport,
};
use serde_json::{Value, json};

fn origin(account: &str) -> SourceId {
    SourceId::new(
        SourceKind::NativeWorkspace,
        "codex",
        account,
        "workspace",
        "device",
    )
    .unwrap()
}
fn list() -> ProjectedList {
    ProjectedList::new(
        origin("consented"),
        7,
        ScopedListSupport::from_generated_protocol(true, true).unwrap(),
    )
}
fn page(id: usize, rows: Vec<Value>, cursor: Option<&str>) -> Vec<u8> {
    serde_json::to_vec(&json!({"id":id,"result":{"data":rows,"nextCursor":cursor}})).unwrap()
}
fn row(id: &str) -> Value {
    json!({"id":id,"name":"Identical title","source":"appServer","preview":"fixture private text","cwd":"/fixture/private/path","turns":[1,2]})
}

#[test]
fn accepts_only_scoped_paginated_list_and_projects_exact_ids() {
    let own = origin("consented");
    let p = list();
    let request = p.next_request(&own, 7).unwrap();
    assert_eq!(request["method"], "thread/list");
    assert_eq!(request["params"]["currentAccountOnly"], true);
    assert_eq!(request["params"]["useStateDbOnly"], true);
    assert_eq!(
        request["params"]["sourceKinds"],
        json!(["cli", "vscode", "appServer"])
    );
    assert!(request["params"]["cursor"].is_null());
    let p = p
        .accept(&own, 7, &page(1, vec![row("exact-a")], Some("opaque/a+")))
        .unwrap();
    let second = p.next_request(&own, 7).unwrap();
    assert_eq!(second["params"]["cursor"], "opaque/a+");
    assert_eq!(second["id"], 2);
    let p = p
        .accept(&own, 7, &page(2, vec![row("exact-b")], None))
        .unwrap();
    assert_eq!(
        p.next_request(&own, 7).unwrap_err(),
        ProjectionError::AlreadyComplete
    );
    let snapshot = p.finish(&own, 7, 10, 20).unwrap();
    let selection = snapshot.select_by_id(&own, "exact-b", 11).unwrap();
    let chat = snapshot.resolve(&selection, 11).unwrap();
    assert_eq!((&*chat.id, &*chat.title), ("exact-b", "Identical title"));
    assert_eq!(snapshot.metadata_for(&own, 11).unwrap().count(), 2);
}

#[test]
fn unsupported_scope_wrong_account_or_generation_cannot_continue() {
    use ProjectionError::*;
    let own = origin("consented");
    for pair in [(false, false), (true, false), (false, true)] {
        assert_eq!(
            ScopedListSupport::from_generated_protocol(pair.0, pair.1).err(),
            Some(UnsupportedScope)
        );
    }
    assert_eq!(
        list().next_request(&origin("other"), 7).unwrap_err(),
        WrongOrigin
    );
    assert_eq!(
        list().accept(&own, 8, &page(1, vec![], None)).err(),
        Some(WrongOrigin)
    );
    assert_eq!(list().finish(&own, 7, 10, 20).err(), Some(Incomplete));
    let empty = list()
        .accept(&own, 7, &page(1, vec![], None))
        .unwrap()
        .finish(&own, 7, 10, 20)
        .unwrap();
    assert_eq!(empty.metadata_for(&own, 11).unwrap().count(), 0);
}

#[test]
fn rejects_protocol_drift_duplicate_history_cycles_and_size_limits() {
    use ProjectionError::*;
    let own = origin("consented");
    for (frame, expected) in [
        (
            br#"{"id":1,"error":{"code":-32602,"message":"Unsupported filter"}}"#.to_vec(),
            ProviderRejected,
        ),
        (br#"{"id":1,"result":{"data":[]}}"#.to_vec(), InvalidFrame),
        (page(2, vec![], None), InvalidFrame),
        (br#"{"id":2,"id":1,"result":{"data":[],"nextCursor":null}}"#.to_vec(), InvalidFrame),
        (br#"{"id":1,"result":{"data":[{"id":"a","id":"b","source":"appServer"}],"nextCursor":null}}"#.to_vec(), InvalidFrame),
        (br#"{"id":1,"result":{"data":[],"nextCursor":null},"error":null}"#.to_vec(), ProviderRejected),
        (
            page(1, vec![json!({"source":"exec","id":"x"})], None),
            InvalidRow,
        ),
        (page(1, vec![row("x"), row("x")], None), DuplicateId),
        (page(1, vec![row("x"); 51], None), LimitExceeded),
        (vec![b' '; 512 * 1024 + 1], LimitExceeded),
    ] {
        assert_eq!(list().accept(&own, 7, &frame).err(), Some(expected));
    }
    let first = || {
        list()
            .accept(&own, 7, &page(1, vec![row("x")], Some("cursor")))
            .unwrap()
    };
    assert_eq!(
        first()
            .accept(&own, 7, &page(2, vec![row("x")], None))
            .err(),
        Some(DuplicateId)
    );
    assert_eq!(
        first()
            .accept(&own, 7, &page(2, vec![], Some("cursor")))
            .err(),
        Some(RepeatedCursor)
    );
    let mut p = list();
    for i in 1..8 {
        p = p
            .accept(&own, 7, &page(i, vec![], Some(&i.to_string())))
            .unwrap();
    }
    assert_eq!(
        p.accept(&own, 7, &page(8, vec![], Some("more"))).err(),
        Some(LimitExceeded)
    );
}

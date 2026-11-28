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
fn issue(list: &mut ProjectedList, owner: &SourceId) -> Value {
    list.next_request(owner, 7).unwrap()["id"].clone()
}
fn page(id: &Value, rows: Vec<Value>, cursor: Option<&str>) -> Vec<u8> {
    serde_json::to_vec(&json!({"id":id,"result":{"data":rows,"nextCursor":cursor}})).unwrap()
}
fn row(id: &str) -> Value {
    json!({"id":id,"name":"Identical title","source":"appServer","preview":"fixture private text","cwd":"/fixture/private/path","turns":[1,2]})
}
fn raw_reply(id: &Value, rest: &str) -> Vec<u8> {
    format!(r#"{{"id":{id},{rest}}}"#).into_bytes()
}

#[test]
fn accepts_only_scoped_paginated_list_and_projects_exact_ids() {
    let own = origin("consented");
    let mut p = list();
    let request = p.next_request(&own, 7).unwrap();
    assert_eq!(request["method"], "thread/list");
    assert_eq!(request["params"]["currentAccountOnly"], true);
    assert_eq!(request["params"]["useStateDbOnly"], true);
    assert_eq!(
        request["params"]["sourceKinds"],
        json!(["cli", "vscode", "appServer"])
    );
    assert!(request["params"]["cursor"].is_null());
    assert_eq!(
        p.next_request(&own, 7).unwrap_err(),
        ProjectionError::RequestOutstanding
    );
    let mut p = p
        .accept(
            &own,
            7,
            &page(&request["id"], vec![row("exact-a")], Some("opaque/a+")),
        )
        .unwrap();
    let second = p.next_request(&own, 7).unwrap();
    assert_eq!(second["params"]["cursor"], "opaque/a+");
    assert_ne!(second["id"], request["id"]);
    let mut p = p
        .accept(&own, 7, &page(&second["id"], vec![row("exact-b")], None))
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
    let mut wrong_generation = list();
    let id = issue(&mut wrong_generation, &own);
    assert_eq!(
        wrong_generation
            .accept(&own, 8, &page(&id, vec![], None))
            .err(),
        Some(WrongOrigin)
    );
    assert_eq!(list().finish(&own, 7, 10, 20).err(), Some(Incomplete));
    let mut p = list();
    let id = issue(&mut p, &own);
    let empty = p
        .accept(&own, 7, &page(&id, vec![], None))
        .unwrap()
        .finish(&own, 7, 10, 20)
        .unwrap();
    assert_eq!(empty.metadata_for(&own, 11).unwrap().count(), 0);
}

#[test]
fn rejects_protocol_drift_duplicate_history_cycles_and_size_limits() {
    use ProjectionError::*;
    let own = origin("consented");
    for (index, expected) in [
        ProviderRejected,
        InvalidFrame,
        UnexpectedReply,
        InvalidFrame,
        InvalidFrame,
        ProviderRejected,
        InvalidRow,
        DuplicateId,
        LimitExceeded,
        LimitExceeded,
        InvalidFrame,
    ]
    .into_iter()
    .enumerate()
    {
        let mut p = list();
        let id = issue(&mut p, &own);
        let frame = match index {
            0 => raw_reply(
                &id,
                r#""error":{"code":-32602,"message":"Unsupported filter"}"#,
            ),
            1 => raw_reply(&id, r#""result":{"data":[]}"#),
            2 => page(&json!("unissued"), vec![], None),
            3 => raw_reply(
                &id,
                r#""id":"duplicate","result":{"data":[],"nextCursor":null}"#,
            ),
            4 => raw_reply(
                &id,
                r#""result":{"data":[{"id":"a","id":"b","source":"appServer"}],"nextCursor":null}"#,
            ),
            5 => raw_reply(
                &id,
                r#""result":{"data":[],"nextCursor":null},"error":null"#,
            ),
            6 => page(&id, vec![json!({"source":"exec","id":"x"})], None),
            7 => page(&id, vec![row("x"), row("x")], None),
            8 => page(&id, vec![row("x"); 51], None),
            9 => vec![b' '; 512 * 1024 + 1],
            10 => page(&json!(1), vec![], None),
            _ => unreachable!(),
        };
        assert_eq!(p.accept(&own, 7, &frame).err(), Some(expected));
    }
    let first = || {
        let mut p = list();
        let id = issue(&mut p, &own);
        p.accept(&own, 7, &page(&id, vec![row("x")], Some("cursor")))
            .unwrap()
    };
    let mut p = first();
    let id = issue(&mut p, &own);
    assert_eq!(
        p.accept(&own, 7, &page(&id, vec![row("x")], None)).err(),
        Some(DuplicateId)
    );
    let mut p = first();
    let id = issue(&mut p, &own);
    assert_eq!(
        p.accept(&own, 7, &page(&id, vec![], Some("cursor"))).err(),
        Some(RepeatedCursor)
    );
    let mut p = list();
    for i in 1..8 {
        let id = issue(&mut p, &own);
        p = p
            .accept(&own, 7, &page(&id, vec![], Some(&i.to_string())))
            .unwrap();
    }
    let id = issue(&mut p, &own);
    assert_eq!(
        p.accept(&own, 7, &page(&id, vec![], Some("more"))).err(),
        Some(LimitExceeded)
    );
}

#[test]
fn same_connection_late_reply_cannot_complete_the_replacement_list() {
    use ProjectionError::*;
    let own = origin("consented");
    let mut abandoned = list();
    let old = issue(&mut abandoned, &own);
    drop(abandoned);
    let late = page(&old, vec![row("late-thread")], None);
    assert_eq!(
        list().accept(&own, 7, &late).err(),
        Some(NoRequestOutstanding)
    );
    let mut replacement = list();
    let current = issue(&mut replacement, &own);
    assert_ne!(old, current);
    assert_eq!(
        replacement.accept(&own, 7, &late).err(),
        Some(UnexpectedReply)
    );
}

#[test]
fn rejects_a_consumed_page_before_and_after_the_next_issue() {
    use ProjectionError::*;
    let own = origin("consented");
    for already_issued in [false, true] {
        let mut p = list();
        let old = issue(&mut p, &own);
        let reply = page(&old, vec![], Some("next"));
        let mut p = p.accept(&own, 7, &reply).unwrap();
        let expected = if already_issued {
            issue(&mut p, &own);
            UnexpectedReply
        } else {
            NoRequestOutstanding
        };
        assert_eq!(p.accept(&own, 7, &reply).err(), Some(expected));
    }
}

#[test]
fn concurrent_observations_share_no_ids_on_the_same_connection() {
    let own = origin("consented");
    let results = std::thread::scope(|scope| {
        let workers: Vec<_> = ["a", "b", "c", "d"]
            .into_iter()
            .map(|thread| {
                let owner = &own;
                scope.spawn(move || {
                    let mut p = list();
                    let id = issue(&mut p, owner);
                    (thread, id, p)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().unwrap())
            .collect::<Vec<_>>()
    });
    let ids: std::collections::BTreeSet<_> = results
        .iter()
        .map(|(_, id, _)| id.as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), results.len());
    assert!(
        ids.iter()
            .all(|id| id.starts_with("athena:constellation:thread-list:"))
    );
    // Deliver the valid replies in the opposite order, while these observations
    // have the same provider, account, workspace, device and generation.
    for (thread, id, p) in results.into_iter().rev() {
        let snapshot = p
            .accept(&own, 7, &page(&id, vec![row(thread)], None))
            .unwrap()
            .finish(&own, 7, 10, 20)
            .unwrap();
        assert_eq!(
            snapshot.metadata_for(&own, 11).unwrap().next().unwrap().id,
            thread
        );
    }
}

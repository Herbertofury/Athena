//! Read-only Codex protocol exercise through a package-owned synthetic child.
//! There is no public arbitrary-binary, account, or transport selection.
use crate::{
    constellation_chat_selection::{
        ChatMetadata, SelectionError, SourceId, SourceKind, SourceSnapshot,
    },
    constellation_codex_exact_read::{NAMESPACE as READ_NAMESPACE, PendingRead, ReadError},
    constellation_codex_projection::{ProjectedList, ProjectionError, ScopedListSupport},
};
use serde::{Deserialize, Deserializer, de::IgnoredAny};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout, Command},
    time::timeout,
};

const FRAME_BYTES: usize = 512 * 1024;
const NOTICES: usize = 8;
const WORK: Duration = Duration::from_secs(8);
const SILENT_WORK: Duration = Duration::from_secs(2);
const CLEANUP: Duration = Duration::from_millis(350);
const INIT: &str = "athena:constellation:synthetic-stdio:initialize";
const ACCOUNT: &str = "athena:constellation:synthetic-stdio:account";
pub const PEER_COMMAND: &str = "--constellation-synthetic-stdio-peer";
const GENERATION: u64 = 1;

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
enum Error {
    Io,
    Frame,
    Exit,
    Deadline,
    Unavailable,
    RequestFromServer,
    TooManyNotices,
    UnexpectedReply,
    Projection(ProjectionError),
    ExactRead(ReadError),
}

#[derive(Clone, Copy)]
enum Case {
    Normal,
    NoAccount,
    Silent,
    Oversized,
    ServerRequest,
    LateReply,
    EarlyExit,
    TooManyNotices,
    ReadWrongThread,
    ReadWrongReply,
    ReadTurns,
    ReadChangedConnection,
    ReadStaleSnapshot,
    ReadRejected,
}

impl Case {
    fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::NoAccount => "no-account",
            Self::Silent => "silent",
            Self::Oversized => "oversized",
            Self::ServerRequest => "server-request",
            Self::LateReply => "late-reply",
            Self::EarlyExit => "early-exit",
            Self::TooManyNotices => "too-many-notices",
            Self::ReadWrongThread => "read-wrong-thread",
            Self::ReadWrongReply => "read-wrong-reply",
            Self::ReadTurns => "read-turns",
            Self::ReadChangedConnection => "read-changed-connection",
            Self::ReadStaleSnapshot => "read-stale-snapshot",
            Self::ReadRejected => "read-rejected",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        [
            Self::Normal,
            Self::NoAccount,
            Self::Silent,
            Self::Oversized,
            Self::ServerRequest,
            Self::LateReply,
            Self::EarlyExit,
            Self::TooManyNotices,
            Self::ReadWrongThread,
            Self::ReadWrongReply,
            Self::ReadTurns,
            Self::ReadChangedConnection,
            Self::ReadStaleSnapshot,
            Self::ReadRejected,
        ]
        .into_iter()
        .find(|case| case.name() == value)
    }
}

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow, default, deserialize_with = "required_method")]
    method: Option<&'a str>,
    #[serde(rename = "id", default, deserialize_with = "present")]
    id_present: bool,
    #[serde(rename = "result", default, deserialize_with = "present")]
    result_present: bool,
    #[serde(rename = "error", default, deserialize_with = "present")]
    error_present: bool,
}

fn required_method<'de, D: Deserializer<'de>>(decoder: D) -> Result<Option<&'de str>, D::Error> {
    <&'de str>::deserialize(decoder).map(Some)
}

fn present<'de, D: Deserializer<'de>>(decoder: D) -> Result<bool, D::Error> {
    IgnoredAny::deserialize(decoder).map(|_| true)
}

struct Wire {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

fn complete_line(line: &mut Vec<u8>) -> Result<(), Error> {
    if line.is_empty() {
        return Err(Error::Exit);
    }
    if line.last() != Some(&b'\n') || line.len() > FRAME_BYTES + 1 {
        return Err(Error::Frame);
    }
    line.pop();
    Ok(())
}

impl Wire {
    async fn send(&mut self, value: &Value) -> Result<(), Error> {
        let mut bytes = serde_json::to_vec(value).map_err(|_| Error::Frame)?;
        if bytes.len() > FRAME_BYTES {
            return Err(Error::Frame);
        }
        bytes.push(b'\n');
        self.input.write_all(&bytes).await.map_err(|_| Error::Io)
    }

    async fn response(&mut self) -> Result<Vec<u8>, Error> {
        let mut notices = 0;
        loop {
            let mut line = Vec::new();
            // Take limits the allocation even when a peer never emits a newline.
            (&mut self.output)
                .take((FRAME_BYTES + 1) as u64)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|_| Error::Io)?;
            complete_line(&mut line)?;
            let env: Envelope = serde_json::from_slice(&line).map_err(|_| Error::Frame)?;
            if let Some(method) = env.method {
                if env.id_present {
                    return Err(Error::RequestFromServer);
                }
                if method.is_empty() || env.result_present || env.error_present {
                    return Err(Error::Frame);
                }
                notices += 1;
                if notices > NOTICES {
                    return Err(Error::TooManyNotices);
                }
                continue;
            }
            if !env.id_present || env.result_present == env.error_present {
                return Err(Error::Frame);
            }
            return Ok(line);
        }
    }

    async fn rpc<T: serde::de::DeserializeOwned>(
        &mut self,
        id: &str,
        method: &str,
        params: Value,
    ) -> Result<T, Error> {
        #[derive(Deserialize)]
        struct Reply<T> {
            id: String,
            result: T,
        }
        self.send(&json!({"id":id,"method":method,"params":params}))
            .await?;
        let reply: Reply<T> =
            serde_json::from_slice(&self.response().await?).map_err(|_| Error::Frame)?;
        if reply.id != id {
            return Err(Error::UnexpectedReply);
        }
        Ok(reply.result)
    }
}

fn source() -> SourceId {
    SourceId::new(
        SourceKind::NativeWorkspace,
        "codex",
        "fixture",
        "workspace",
        "device",
    )
    .expect("fixed synthetic identity")
}

async fn observe(wire: &mut Wire, case: Case) -> Result<SourceSnapshot, Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Initialized {
        codex_home: String,
        user_agent: String,
        platform_family: String,
        platform_os: String,
    }
    #[derive(Deserialize)]
    #[serde(tag = "type")]
    enum SyntheticAccount {
        #[serde(rename = "fixture")]
        Fixture,
    }
    #[derive(Deserialize)]
    struct AccountResponse {
        account: Option<SyntheticAccount>,
    }
    let init: Initialized = wire.rpc(INIT, "initialize", json!({
        "clientInfo": {"name":"athena_synthetic_stdio","title":"Athena synthetic stdio","version":"0.1.0"},
        "capabilities": {"experimentalApi":true}
    })).await?;
    if [
        init.codex_home,
        init.user_agent,
        init.platform_family,
        init.platform_os,
    ]
    .iter()
    .any(String::is_empty)
    {
        return Err(Error::Frame);
    }
    wire.send(&json!({"method":"initialized"})).await?;
    let who: AccountResponse = wire
        .rpc(ACCOUNT, "account/read", json!({"refreshToken":false}))
        .await?;
    if who.account.is_none() {
        // Real Codex may return an empty scoped list while unauthenticated.
        // Do not ask for it, and never surface that as verified empty history.
        return Err(Error::Unavailable);
    }
    let source = source();
    let scope =
        ScopedListSupport::from_generated_protocol(true, true).map_err(Error::Projection)?;
    let mut list = ProjectedList::new(source.clone(), GENERATION, scope);
    loop {
        let request = match list.next_request(&source, GENERATION) {
            Ok(value) => value,
            Err(ProjectionError::AlreadyComplete) => break,
            Err(other) => return Err(Error::Projection(other)),
        };
        wire.send(&request).await?;
        list = list
            .accept(&source, GENERATION, &wire.response().await?)
            .map_err(Error::Projection)?;
    }
    // A fixed local timeline is fine for this fixture; it is not real freshness.
    let snapshot = list
        .finish(&source, GENERATION, 10, 20)
        .map_err(Error::Projection)?;
    let chosen = snapshot
        .select_by_id(&source, "fixture-b", 11)
        .map_err(|error| Error::ExactRead(ReadError::Selection(error)))?;
    let (pending, request) = PendingRead::issue(&chosen, &source, GENERATION, &snapshot, 11)
        .map_err(Error::ExactRead)?;
    wire.send(&request).await?;
    let response = wire.response().await?;
    let refreshed;
    let current = if matches!(case, Case::ReadStaleSnapshot) {
        // Simulate the shell replacing its observation while the read is in flight.
        // Keeping even identical rows and timestamps does not preserve a selection.
        refreshed = SourceSnapshot::observed(
            source.clone(),
            10,
            20,
            [
                ChatMetadata {
                    id: "fixture-a".into(),
                    title: "Same title".into(),
                },
                ChatMetadata {
                    id: "fixture-b".into(),
                    title: "Same title".into(),
                },
            ],
        )
        .map_err(|_| Error::Frame)?;
        &refreshed
    } else {
        &snapshot
    };
    let current_generation = if matches!(case, Case::ReadChangedConnection) {
        GENERATION + 1
    } else {
        GENERATION
    };
    pending
        .accept(&source, current_generation, current, 12, &response)
        .map_err(Error::ExactRead)?;
    Ok(snapshot)
}

struct Outcome {
    projection: Result<SourceSnapshot, Error>,
    exited_cleanly: bool,
    forced_kill: bool,
}

async fn run_case(executable: &std::path::Path, case: Case) -> Result<Outcome, Error> {
    let mut child = Command::new(executable)
        .args([PEER_COMMAND, case.name()])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| Error::Io)?;
    let mut wire = Wire {
        input: child.stdin.take().ok_or(Error::Io)?,
        output: BufReader::new(child.stdout.take().ok_or(Error::Io)?),
    };
    let work = if matches!(case, Case::Silent) {
        SILENT_WORK
    } else {
        WORK
    };
    let projection = timeout(work, observe(&mut wire, case))
        .await
        .unwrap_or(Err(Error::Deadline));
    drop(wire); // EOF to a well-behaved child, and stop retaining any pipe data.
    let (status, forced_kill) = match timeout(CLEANUP, child.wait()).await {
        Ok(status) => (status.map_err(|_| Error::Io)?, false),
        Err(_) => {
            child.start_kill().map_err(|_| Error::Io)?;
            let status = timeout(WORK, child.wait())
                .await
                .map_err(|_| Error::Deadline)?
                .map_err(|_| Error::Io)?;
            (status, true)
        }
    };
    Ok(Outcome {
        projection,
        exited_cleanly: status.success() && !forced_kill,
        forced_kill,
    })
}

pub async fn verify() -> Result<Value, &'static str> {
    let executable =
        std::env::current_exe().map_err(|_| "Synthetic stdio executable unavailable")?;
    let run = |case| run_case(&executable, case);
    let normal = run(Case::Normal)
        .await
        .map_err(|_| "Synthetic stdio process error")?;
    let snapshot = normal
        .projection
        .map_err(|_| "Synthetic metadata projection failed")?;
    let source = source();
    let chosen = snapshot
        .select_by_id(&source, "fixture-b", 11)
        .map_err(|_| "Missing fixture chat")?;
    let metadata = snapshot
        .resolve(&chosen, 11)
        .map_err(|_| "Selected fixture chat unavailable")?;
    if !normal.exited_cleanly
        || metadata.id != "fixture-b"
        || snapshot
            .metadata_for(&source, 11)
            .map_err(|_| "Fixture index unavailable")?
            .count()
            != 2
    {
        return Err("Synthetic stdio completion failed");
    }
    for (case, error) in [
        (Case::NoAccount, Error::Unavailable),
        (Case::Silent, Error::Deadline),
        (Case::Oversized, Error::Frame),
        (Case::ServerRequest, Error::RequestFromServer),
        (
            Case::LateReply,
            Error::Projection(ProjectionError::UnexpectedReply),
        ),
        (Case::EarlyExit, Error::Exit),
        (Case::TooManyNotices, Error::TooManyNotices),
        (
            Case::ReadWrongThread,
            Error::ExactRead(ReadError::WrongThread),
        ),
        (
            Case::ReadWrongReply,
            Error::ExactRead(ReadError::Projection(ProjectionError::UnexpectedReply)),
        ),
        (
            Case::ReadTurns,
            Error::ExactRead(ReadError::Projection(ProjectionError::InvalidFrame)),
        ),
        (
            Case::ReadChangedConnection,
            Error::ExactRead(ReadError::Projection(ProjectionError::WrongOrigin)),
        ),
        (
            Case::ReadStaleSnapshot,
            Error::ExactRead(ReadError::Selection(SelectionError::Stale)),
        ),
        (
            Case::ReadRejected,
            Error::ExactRead(ReadError::Projection(ProjectionError::ProviderRejected)),
        ),
    ] {
        let outcome = run(case)
            .await
            .map_err(|_| "Synthetic stdio process cleanup failed")?;
        if outcome.projection.err() != Some(error)
            || (matches!(case, Case::Silent) && !outcome.forced_kill)
            || (matches!(case, Case::NoAccount) && !outcome.exited_cleanly)
        {
            return Err("Synthetic stdio failure case did not close safely");
        }
    }

    Ok(json!({
        "evidence":"synthetic-child-stdio-only",
        "scoped_paginated_metadata":true,
        "missing_account_is_unavailable":true,
        "deadlines_and_frame_bounds":true,
        "notifications_distinguished_from_requests":true,
        "late_reply_refused":true,
        "exact_selected_thread_read":true,
        "turns_and_noncorrelated_read_refused":true,
        "read_revalidates_snapshot_and_connection":true,
        "child_exit_and_cleanup_verified":true,
        "live_codex_account_or_device_tested":false
    }))
}

fn peer_read(input: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut line = Vec::new();
    (&mut *input)
        .take((FRAME_BYTES + 1) as u64)
        .read_until(b'\n', &mut line)?;
    if line.is_empty() {
        return Ok(None);
    }
    complete_line(&mut line).map_err(|_| io::Error::other("Invalid synthetic stdin frame"))?;
    serde_json::from_slice(&line)
        .map(Some)
        .map_err(io::Error::other)
}

fn peer_write(out: &mut impl Write, value: Value) -> io::Result<()> {
    serde_json::to_writer(&mut *out, &value)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn expect(input: &mut impl BufRead, method: &str) -> io::Result<Value> {
    let value = peer_read(input)?.ok_or_else(|| io::Error::other("Missing synthetic request"))?;
    if value["method"] != method {
        return Err(io::Error::other("Unexpected synthetic method"));
    }
    Ok(value)
}

/// Hidden process mode accepts a fixed fixture case, and no path or command.
pub fn synthetic_peer(value: &str) -> io::Result<()> {
    let case = Case::parse(value).ok_or_else(|| io::Error::other("Unknown synthetic case"))?;
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let init = expect(&mut input, "initialize")?;
    if init["id"] != INIT
        || init["params"]["clientInfo"]["name"] != "athena_synthetic_stdio"
        || init["params"]["capabilities"]["experimentalApi"] != true
    {
        return Err(io::Error::other("Invalid synthetic initialize"));
    }
    if matches!(case, Case::EarlyExit) {
        return Ok(());
    }
    if matches!(case, Case::Silent) {
        std::thread::sleep(Duration::from_secs(30));
        return Ok(());
    }
    if matches!(case, Case::Oversized) {
        return out.write_all(&vec![b'x'; FRAME_BYTES + 2]);
    }
    if matches!(case, Case::ServerRequest) {
        return peer_write(&mut out, json!({"method":"fixture/request","id":null}));
    }
    let notice = json!({"method":"fixture/notification","params":{}});
    if matches!(case, Case::TooManyNotices) {
        for _ in 0..=NOTICES {
            peer_write(&mut out, notice.clone())?;
        }
        return Ok(());
    }
    peer_write(&mut out, notice)?;
    peer_write(
        &mut out,
        json!({
            "id":INIT,"result":{"userAgent":"fixture","platformFamily":"fixture","platformOs":"fixture","codexHome":"/fixture/codex"}
        }),
    )?;
    if expect(&mut input, "initialized")?.get("id").is_some() {
        return Err(io::Error::other("Initialized must be a notification"));
    }
    let who = expect(&mut input, "account/read")?;
    if who["id"] != ACCOUNT || who["params"]["refreshToken"] != false {
        return Err(io::Error::other("Synthetic account read would refresh"));
    }
    let account = if matches!(case, Case::NoAccount) {
        Value::Null
    } else {
        json!({"type":"fixture"})
    };
    peer_write(&mut out, json!({"id":ACCOUNT,"result":{"account":account}}))?;
    if !account.is_null() {
        let list = |input: &mut io::StdinLock<'_>, cursor: Value| -> io::Result<Value> {
            let req = expect(input, "thread/list")?;
            if !req["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("athena:constellation:thread-list:"))
                || req["params"]
                    != json!({
                        "currentAccountOnly":true,"useStateDbOnly":true,"sourceKinds":["cli","vscode","appServer"],
                        "archived":false,"sortKey":"updated_at","sortDirection":"desc","limit":50,"cursor":cursor
                    })
            {
                return Err(io::Error::other("Synthetic list scope mismatch"));
            }
            Ok(req["id"].clone())
        };
        let first = list(&mut input, Value::Null)?;
        let reply = |id: &Value, thread, cursor| {
            json!({
                "id":id,"result":{"data":[{"id":thread,"source":"appServer","name":"Same title"}],"nextCursor":cursor}
            })
        };
        peer_write(&mut out, reply(&first, "fixture-a", Some("next-fixture")))?;
        let next = list(&mut input, json!("next-fixture"))?;
        if next == first {
            return Err(io::Error::other("Synthetic list reused a request ID"));
        }
        let id = if matches!(case, Case::LateReply) {
            &first
        } else {
            &next
        };
        peer_write(&mut out, reply(id, "fixture-b", None))?;
        if !matches!(case, Case::LateReply) {
            let read = expect(&mut input, "thread/read")?;
            if !read["id"]
                .as_str()
                .is_some_and(|id| id.starts_with(READ_NAMESPACE))
                || read["params"] != json!({"threadId":"fixture-b","includeTurns":false})
            {
                return Err(io::Error::other("Synthetic read scope mismatch"));
            }
            let requested_id = if matches!(case, Case::ReadWrongReply) {
                &next
            } else {
                &read["id"]
            };
            if matches!(case, Case::ReadRejected) {
                peer_write(
                    &mut out,
                    json!({"id":requested_id,"error":{"code":-32602,"message":"fixture-private-error"}}),
                )?;
            } else {
                let thread = if matches!(case, Case::ReadWrongThread) {
                    "fixture-a"
                } else {
                    "fixture-b"
                };
                let turns = if matches!(case, Case::ReadTurns) {
                    json!([{"marker":"fixture-private-turn"}])
                } else {
                    json!([])
                };
                peer_write(
                    &mut out,
                    json!({
                        "id":requested_id,"result":{"thread":{"id":thread,"source":"appServer","ephemeral":false,
                            "name":"Same title","turns":turns,"preview":"fixture-private-preview","cwd":"fixture-private-path"}}
                    }),
                )?;
            }
        }
    }
    if peer_read(&mut input)?.is_some() {
        return Err(io::Error::other("Unexpected synthetic operation"));
    }
    Ok(())
}

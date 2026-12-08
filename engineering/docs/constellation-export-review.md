# Review a local Project Constellation v7 export

From a verified unified Athena package, explicitly select a stopped local
Project Constellation export:

```text
./atlas-lab review-constellation-v7 /path/to/export.json
```

On Windows use `atlas-lab.exe`. No browser, network request, account, file
rewrite, import, or restore is involved. The JSON receipt reports only
coverage, writer-reported counts, bounded export omissions, basic dangling
turn/revision links, and selected artifact and lifecycle counts. Missing is
distinct from empty. Unsupported or malformed exports are refused without
echoing file paths, row IDs or raw content. Files above 16 MiB remain outside
this preview; keep the original and do not truncate it. Review only stopped
exports from trusted local directories.

Add `--include-fingerprint` only when a private exact-byte comparison is
needed. SHA-256 is omitted by default. Keep the receipt private when the
counts or fingerprint are sensitive. A fingerprint is not authentication
or proof a report can be restored. This preview does not certify full
migration, browser attachment fidelity, owner data or source retirement.

## Find collections that need review

In the local browser, select **Show only collections that need review** in
Backup coverage. This keeps absent or capped collections and known omissions,
plus lifecycle count mismatches or records Athena cannot classify. The
collection card explains why it is listed. An unrecognized record leaves
the open count unverified; it does not prove the source is missing anything.

## Reviewing a saved gzip backup

Select the original gzip file with the same command. Athena detects its gzip
signature rather than trusting its extension, then decodes one member in
memory. There is no temporary unpacked file. Both selected and actually
decoded bytes are limited to 16 MiB. Corrupt, truncated or concatenated
members and trailing bytes are refused.

With fingerprint opt-in, `exact_input_sha256` hashes the unchanged decoded
JSON bytes and `selected_gzip_sha256` separately hashes the selected archive.
The latter is absent for plain JSON. Neither hash appears by default. The
standalone checker still does not verify snapshot/journal bundle pairings.

## Run the native exact-chat selection proof

```text
./atlas-lab verify-constellation-chat-selection
```

This built-in synthetic fixture proves read-only metadata selection. Same
titles and even reused chat IDs are resolved only inside the exact source
kind, provider, account, workspace and device. A selection from a replaced
observation does not silently reopen. Offline, revoked, quota-limited and
stale are not an empty history. Only an observed, current empty snapshot
is empty. The receipt includes neither IDs nor titles.

The command takes no file or account arguments. It does not read a legacy
export, enumerate real conversations, or open or modify a conversation.
A future source adapter must supply separately authorized source identities
and honest freshness on a monotonic clock before calling the selector.
Every new process-local observation invalidates earlier selection handles,
even when source IDs, chat IDs and timestamps repeat. Do not invent missing
source identities from a title or infer a connected account from a saved export. Release acceptance for actual
accounts, native clients, browser containers and supported actions remains
open in [#60](https://github.com/Herbertofury/Athena/issues/60#constellation-real-chats-and-multi-account-acceptance).

## Codex App Server: offline contract fixture

The native source contains a bounded metadata projection test against the
[documented App Server](https://learn.chatgpt.com/docs/app-server). Offline
schema generation from Codex CLI 0.172.0-alpha.2 confirmed support for the
account-visible and indexed-only filters. The fixture requires both, keeps
a cursor bound to one source and connection generation, and projects only
an exact ID and optional display name. A missing name does not fall back
to the first message. Bad scope, provider rejection, incomplete pages,
invalid rows, replayed cursors, or duplicate IDs fail the observation. The
[protocol supports string request IDs](https://github.com/openai/codex/blob/acd540f1581bf30f963fccbcce43ac494102242c/codex-rs/app-server-protocol/src/rpc.rs#L13-L21).
The projection reserves `athena:constellation:thread-list:` IDs process-wide
and accepts only the exact outstanding reply for the observation. It
rejects an unsolicited reply, a repeated page reply, or a late reply to
an abandoned observation even on the same connection generation. A future
transport must preserve that reserved namespace; it is not an auth token.

This is not a transport, an account grant, or evidence that a live client
honors the requested scope. Connection generation and authenticated store
identity must come from a future trusted adapter. No app-server process,
account, chat store, preview, file path, or message is exposed by the test.

### Verify the child stdio path offline

```text
./atlas-lab verify-constellation-codex-stdio
```

This uses the packaged engine itself as a fixed synthetic child, not a
user-selected binary or an attached Codex process. It exercises newline
framing, initialization and notification handling, scoped pagination,
reply correlation, a total deadline, and child exit/cleanup. It has no
arguments, network access path, account, credential, or chat store.
An account missing from the read response is not an empty chat history.

After the bounded listing, this same fixture issues one documented
[`thread/read`](https://learn.chatgpt.com/docs/app-server#read-a-stored-thread-without-resuming)
for the exact selected ID with `includeTurns: false`. A second chat with the
same title is not a match. The read reply must correlate to its own request
and arrive while the original source, connection generation and selection
snapshot are still current. The guard rejects unexpected thread IDs, turns,
ephemeral threads, provider errors, replaced observations and connection
changes without falling back to another chat. Private-looking preview and
path fixture fields are ignored; the receipt contains only outcome flags.
This verifies a read-only revalidation boundary, not a real account, chat
open, resume, rename, or access to conversation content.

A separate disposable-home, network-isolated check of Codex CLI
0.172.0-alpha.2 confirmed the request shapes and the unauthenticated
behavior: the account was absent even though the scoped list returned
zero rows. That observation does not establish authentication, filter
semantics with real rows, or a supported live account route.

### Refused review and project list responses

The browser cancels a review-error body above 1 KiB and only displays known local
backup validation messages. A project list is capped at 4 MiB and must match
the 128-row metadata contract without duplicate IDs or extra fields. If a search
response cannot be accepted, the previous results and selected projects remain
available. Neither response path imports projects or changes the chosen file.

### Candidate download readback

Before offering a staged candidate for download, the browser matches each
returned project against the exact reviewed identity, name, timestamp, stage,
and ownership. It checks the destination fingerprint and refuses extra
project content. A matching row count alone is not sufficient. A refusal
keeps the existing project selection and both source files unchanged.

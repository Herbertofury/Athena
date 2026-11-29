# Shared provider release contract v1

First implementation slice of [M1 / Athena #363](https://github.com/Herbertofury/Athena/issues/363). This is a dependency-free TypeScript reference and synthetic fixture suite, not a complete provider adapter or declaration of cross-project parity. Run `node --experimental-strip-types --test github-release.test.mjs` from this directory (Node 22+). The exact reference and test blobs were exercised locally on Node 22.16.0, three test groups passed. Consumers pin the reviewed source blob and retain local independent operation; changes flow back here before re-vendoring. No online runtime dependency.

Borrow the strongest ideas from [Modhunter's release parser](https://github.com/Herbertofury/Modhunter/blob/f5bf5e616baf04600d92a532509b3475d2d5e1ba/native/crates/modhunter-core/src/source_adapters/parsers.rs): bind repository, stable release ID/tag, asset ID, exact URL and provider digest/size. Accept a missing digest as unknown, never as a verified provider hash. Reject ambiguous/foreign/incomplete assets instead of silently reporting success. Distinguish HTTP failures from no release; only the caller can establish whether archive fallback is appropriate. This reference parses assets present in the response; it does not establish complete paginated history or file availability. Preserve all permitted asset types (not just mod archives), and validate the actual transfer before promotion. Keep host-specific schemas/operations.

Current official [GitHub releases](https://docs.github.com/en/rest/releases/releases) and [release assets](https://docs.github.com/en/rest/releases/assets) docs reviewed November 24, 2026; API example version 2026-03-10. No live provider requests, performance or end-to-end acceptance claimed by fixture tests. The Rust/Go implementations may consume the same behavioral contract without replacing native code. Open issue tracks actual multi-host acceptance.

## Verified streaming transfer

One backpressure-aware pipeline stages files on the destination filesystem, verifies provider size/digest when present, enforces actual received-byte limits and promotes only after the writer closes. HTTP failures retain status and Retry-After for caller policy. The loopback fixture exercises truncated transfers, wrong size/hash, path rejection, a chunked size overrun, throttling, successful replacement and last-good preservation. Node 22.16.0: four test groups pass across the two suites. This is scoped transfer correctness, not authenticated redirect policy, crash-durability or native performance evidence. Consumer-specific routing and authorization remain with each host.

### Optional recovery within one transfer

Use `resumeOnce: true` on a caller-approved exact file with a known size and
SHA-256 or SHA-512. On a body transport failure with a nonempty staged prefix
and a strong ETag, the reference can make one additional request to the same
URL with `Range` and `If-Range`, inside the same deadline. It requests identity
encoding and refuses redirects in this mode. It appends only an exact 206
with matching ETag and complete expected range. A 200 replaces the staged
prefix from zero; a 416 or inconsistent range is a failure. In either success
case the complete staged bytes are hashed before publication.

See [RFC 9110 If-Range](https://www.rfc-editor.org/rfc/rfc9110.html#section-13.1.5)
and [combining partial responses](https://www.rfc-editor.org/rfc/rfc9110.html#section-15.3.7.3).
This is an opt-in, loopback-verified transport path. It keeps the existing
behavior when omitted; it does not implement durable resume across process
restarts, link renewal, entitlement, live provider acceptance, or consumer
adoption.

## Modrinth exact-file selection

`modrinthVersionFiles` accepts a public response from [Get a version](https://docs.modrinth.com/api/operations/getversion/) and a caller-resolved provider project ID and version ID. It keeps main and supplemental files separate, checks version ownership and the exact CDN path, and requires a valid SHA-512 and size. The exact version-bound API response may use a legacy CDN path with its own version number, as supported by [ModHunter’s production parser](https://github.com/Herbertofury/Modhunter/blob/83cd7c25c541279bccca9c1851789b4d24535276/native/crates/modhunter-core/src/source_adapters/parsers.rs). The file digest is still required. The primary marker is display metadata, not permission to silently select another file. Pick by SHA-512; if identical content has multiple filenames, also pass the exact filename. Unsupported URLs or missing evidence fail rather than falling back to an arbitrary file.

`selectModrinthTransfer` makes a request for the existing staging pipeline. Its redirect policy rejects redirects instead of following a portal or forwarding headers. The staging pipeline verifies the exact SHA-512 in the original stream before replacing a destination; SHA-256 remains available as a local receipt. Generic GitHub behavior is unchanged. This is not an installer, a Modrinth search or compatibility API, or evidence of consumer adoption.

Run `node --experimental-strip-types --test *.test.mjs` in this directory. Synthetic tests cover same-version siblings, encoded filenames, case-sensitive IDs, wrong project/version routes, digest ambiguity, mismatching bytes, and preservation of an existing file on rejection. Only public metadata was checked externally. No mod binaries, user accounts or private assets are required by CI. Next consumer evidence remains Enderloom and ModHunter against the same version/file contract.

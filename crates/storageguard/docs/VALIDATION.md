# StorageGuard 0.2.0 validation record

Validation date: November 29, 2026. The current local runtime checkpoint is
`93972cbd2bee3265cf6ad7ba074833552616f224`. Its 25 assessed runtime inputs correspond
to public checkpoint `78f56866af686df70d141912186f2cfe5ee9fda3`, including the final
CLI help text and strengthened help regression. That public checkpoint passed
native Linux/Windows CI and Athena's application acceptance. This record separates
those executed results from controlled performance comparisons, historical
checkpoints and the final documentation/release candidate's publication gates.

Subsequent documentation/evidence commits must preserve the assessed runtime
inputs. At release, the publisher must independently verify the exact final
candidate's native jobs, Athena application checks, live Wiki and archives.
Its external release receipt must identify that candidate, actual successful
jobs and packaged binary hashes. Runtime-checkpoint receipts do not assert that
later candidate gates have already run or that a 0.2.0 release already exists.

## Local runtime acceptance

The final local Linux run passed **127 ordinary release-profile Rust tests** plus
the separately selected real Rustic and Restic tests: **129 top-level Rust test
executions**, with no failures. Internal abrupt-exit and recovery subprocesses are
covered by their named tests and are not counted again. All **seven Python
release-provenance tests**, formatting, strict Linux lint and Windows-target
compile/lint passed. The actual Cargo/Rustup alias probe and offline locked
metadata operation also passed.

All **25 assessed source/build/test files** matched checkpoint
`93972cbd2bee3265cf6ad7ba074833552616f224` and remained unchanged throughout local
validation. The source-manifest SHA-256 is
`f21e9278dd490db68bb87ee2a00b5b252ea56f1aed60d0d1c7ce1e0bc07b6454`.
The **2,234,104-byte** tested executable has SHA-256
`5b335f65901560151951b7b674f09f273e800311b65d67cd4454279f8ad6fbb3`.
Both current real backend receipts and the final 110-process comparison identify
that same executable. Earlier binaries and cohorts are retained as historical
evidence, not substituted for the current acceptance.

The passing diagnostic output exercised the `statx`/fdinfo mount identity
comparison on two held handles. Background workers were observed gone after
6 and 15 microseconds, within the strict two-second bound. Those observations
come from the full suite; they are diagnostic observations, not a latency promise.

The [local validation receipt](../evidence/local-validation.json) records these
results, command provenance and source/binary hashes. Tracked evidence consists
of compact summaries; raw command logs are retained privately. An independent
backend review compared original and summarized receipts, all 25 source hashes,
both actual backend executable hashes, the final StorageGuard binary and the
successful native command-log hashes. Every original native backend-result field
was preserved; private launch paths are omitted from public summaries. Separate
recovery and CLI reviews checked the changed restoration,
preview, selection and concurrency behavior.

| Validation scope | Status |
| --- | --- |
| Local Linux functional suite and both real backup backends | Passed: 129 Rust executions |
| Python release-provenance checks | Passed: seven tests |
| Formatting and strict Linux lint | Passed |
| Windows-target compile/lint | Passed; does not execute Windows code |
| Published runtime checkpoint: native Linux | Passed: 127 ordinary Rust tests + one real Rustic test; seven Python tests |
| Published runtime checkpoint: native Windows | Passed: 102 ordinary Rust tests + one real Rustic test; seven Python tests |
| Published help-runtime checkpoint: Athena build/test/browser acceptance | Passed at the exact public source SHA |
| Final documentation/release candidate: native CI and Athena checks | Publisher must verify exact-candidate results at release |
| Final candidate: live Wiki, archives and release publication | Publisher must verify and record actual results at release |
| Protected cold comparison tail | Empirical p99 remains about 4.96% higher; interpretation and repeatability limits are disclosed below |

## Native CI for the published runtime checkpoint

The [completed native runtime run](https://github.com/Herbertofury/Athena/actions/runs/46314651807)
tested exactly **`78f56866af686df70d141912186f2cfe5ee9fda3`** and concluded
**success**. The [compact native/application CI receipt](../evidence/native-ci-help-runtime.json)
records the actual run/job identities, test counts, native receipt booleans,
fixture counts, executable hashes, application step results and SHA-256 hashes
of the UTF-8 decoded job logs. It contains no raw log bodies or host paths.

| Native platform at this checkpoint | Ordinary release-profile Rust tests | Separate real Rustic CLI test | Python release-provenance tests | Result |
| --- | ---: | ---: | ---: | --- |
| [Linux](https://github.com/Herbertofury/Athena/actions/runs/46314651807/job/141508662899) | 127 | 1 | 7 | Passed, including strict lint, native CLI smoke, packaging and artifact upload |
| [Windows](https://github.com/Herbertofury/Athena/actions/runs/46314651807/job/141508662692) | 102 | 1 | 7 | Passed, including strict lint, native CLI smoke, packaging and artifact upload |

These are **128 Linux / 103 Windows top-level Rust executions** in this workflow.
The separately accepted local Restic test is not counted as a CI execution.
Both actual native Rustic receipts restored **24 files / 3,277,286 bytes** and
passed all five new custom-policy, literal-sibling, caller-relative policy,
active-output and restore/output-overlap sentinels. Both also passed full-data
checking, independent content comparison and unchanged-snapshot deduplication;
both correctly retain `metadata_fidelity_verified: false`.

The CI-built executable identities are distinct from the local `5b335f65...6fbb3`
build recorded above:

| Native CI executable | SHA-256 from its actual Rustic receipt |
| --- | --- |
| Linux | `2669336ca73b5397f02e38e50b91b0149c30f953389f245546ff51f7cde95f39` |
| Windows | `09d90b590b2511014a7ec1f475a61572f8c6c16376a23f81533cf9c9281ce1af` |

The [Athena learning run](https://github.com/Herbertofury/Athena/actions/runs/46314651747)
also concluded **success** for that exact source. Its [actual learning job](https://github.com/Herbertofury/Athena/actions/runs/46314651747/job/141508662355)
passed the build, unit tests, exact Pages-artifact readiness, isolated storage
experiment and generated-content freshness. All required Chromium checks passed:
progress persistence/recovery, project continuity, project browsing, guidance
reading/reference exports, training missions and the unified public app. The
completed job uploaded its acceptance artifact.

The feature-branch run's release job was skipped. Uploaded Actions artifacts do
not establish a published release. These jobs accept the named help-runtime
source. Exact final documentation/release-candidate jobs and live Wiki readback
are separately verified by the publisher at release.

## Historical native CI: prior source only

The earlier second-pass local checkpoint
`453ab750f5e8aacb7bd276e39251bec423eaeb9f` produced executable
`80f2b1356bbfbe2b03752e05f9f0763691220c8569bf685c22e1623f5a68b374`.
Its equivalent public runtime checkpoint was
`37c23c04472e6359ffe2bbd35520349c3af181b9`. The successful [earlier second-pass native run](https://github.com/Herbertofury/Athena/actions/runs/46313948268)
and its preserved [native runtime receipt](../evidence/native-ci-runtime.json)
remain historical evidence. They predate the final help update and do not replace
the current `93972cbd...` local acceptance or `78f56866...` native/application runs.

The [native CI workflow](https://github.com/Herbertofury/Athena/blob/main/.github/workflows/storageguard.yml)
defines release-profile Linux and Windows tests, Python release-provenance tests,
strict lint, real Rustic recovery, CLI smoke and single-folder packaging. Those
jobs must run successfully for the exact candidate before publication.

The [earlier runtime run](https://github.com/Herbertofury/Athena/actions/runs/46300641020)
tested **`06ed5f7c795da9fe250ca70b77c4406ced27948a`**, before the second-pass fixes:

| Historical native platform | Ordinary release-profile Rust tests | Separate real Rustic CLI test | Python release-provenance tests | Historical result |
| --- | ---: | ---: | ---: | --- |
| [Linux](https://github.com/Herbertofury/Athena/actions/runs/46300641020/job/141464486795) | 109 | 1 | 6 | Passed, including lint, executable smoke and packaging |
| [Windows](https://github.com/Herbertofury/Athena/actions/runs/46300641020/job/141464486571) | 85 | 1 | 6 | Passed, including crash recovery, direct hardlink selectors, lint, smoke and packaging |

Those historical jobs restored the then-current **23-file** Rustic corpus and
provide evidence for that earlier implementation only. Current runtime Windows
execution and the new five backend sentinels are established by the separate
`78f56866...` run above. Neither set of earlier jobs accepts a later final candidate.

## Concrete failure modes covered

- **Policy and protection:** stale concurrent edits, invalid compression before
  persistence, linked/special policy or state ancestors, private permission
  preservation, attempted development-root switches, protected future paths,
  exclusions inside disposable trees, multiple exclusions during apply recheck,
  active/malformed/dangling/hardlinked leases, and reports aimed at protected,
  leased or internal locations.
- **Inventory and approved batches:** complete sorted/deep traversal with handle
  eviction, hardlink-aware allocation, mount identity, directory mutation,
  bounded file hashing against growth/truncation, cancellation during enumeration,
  explicitly bounded partial audits, Windows case/namespace aliases, duplicate
  file identities, replaced inodes, modified bytes with preserved length/mtime,
  new files after review, changed policy, expiration and forged approval records.
- **Recovery:** strict original-local receipt paths and schema/state validation,
  forged removed-allocation totals, altered staged data, missing or changed files
  already marked restored, authentic 0.1 interrupted/deleted receipts, no-overwrite
  conflicts, and receipt capacity checks before any move. A partial restore with
  deleted or unavailable entries retains the complete JSON receipt and returns
  exit code 5, including on a repeated call.
- **Abrupt interruption:** test-only child processes exit without running cleanup
  destructors after reversible moves 1, 16 and 17, after all 33 staging moves,
  and immediately after real unlinks 1, 17 and 33 before their receipt update.
  A fresh process recovers from the persisted receipt. Cases also cover the
  durable deleting barrier before the first unlink, handled midbatch conflicts,
  changed staged bytes, changed restored bytes absent from the last checkpoint,
  and files moved outside the two recorded locations. Protected and unselected
  data remain independently checked.
- **Process execution:** bound native executable identity through launch, explicit
  Unix invocation aliases, literal arguments, nonzero exits, both streams, bounded
  diagnostic capture, complete raw output files, timeouts, cancellation, and
  descendant containment. Output destinations are all validated before creation.
  Linux keeps the leader unreaped until group cleanup completes.
- **CLI and release integrity:** discoverable backup actions, structured argument
  failures, explicit first-use initialization guidance, root read-only audit,
  broken pipes without a panic, `doctor` nonzero status for failed configured
  tools, exact archive file sets, unsafe/case-aliased archive entries, tampered
  archives, stale/incomplete source manifests, missing new backend sentinels,
  and a packaged executable different from the one used for native Rustic proof.

The bounded reversible checkpoint design retains a complete synced initial
manifest and phase/error/final barriers. Every file still receives policy/lease,
identity/content and filesystem checks. Namespace moves still synchronize their
source/destination directories on Linux. Each successful irreversible unlink is
followed by a complete receipt update; abrupt-exit tests cover the window between
unlink and persistence. No deletion occurs before the full staged/deleting
barrier. Receipts may lag at most 16 completed reversible moves immediately before
a checkpoint, with recovery based on recorded identity, original hash and the
exact derived staging path. These checks cover process interruption, without
claiming a universal power-loss transaction.

## Real backup and restore evidence

The [Rustic Linux receipt](../evidence/rustic-linux-roundtrip.json) records actual
Rustic 0.12.0 operations through the tested release-profile StorageGuard CLI. Its
StorageGuard SHA-256 is the local `5b335f65...6fbb3` executable above. Each release
platform archive must contain its own native `rustic-round-trip.json` whose
recorded StorageGuard SHA-256 equals the packaged executable. The published
runtime checkpoint additionally passed the actual Windows workflow described in
the native CI section; the local Linux receipt alone does not prove Windows
behavior.

The Rustic fixture has **24 regular files totaling 3,277,286 bytes**. The workflow
covers initialization, first backup, an unchanged incremental backup with zero
new file bytes, full-data integrity checking, snapshot listing, nondestructive
retention preview, explicit compression configuration, fresh restore by full
snapshot ID, independent content hashes, an empty directory and a cleanup-
protected Unicode file. Root state/policy/credentials and literal disposable
paths are excluded, while nested state/policy templates and metacharacter siblings
survive. A wrong password produces CLI exit code 6. `doctor` is exercised as part
of the actual CLI workflow rather than replaced by a command-builder-only test.

Both native backend tests additionally execute a backup/restore pair with raw
stdout/stderr files, compare complete captured output, verify exclusion of the
actual custom-named policy and current output files, and reject a restore/output
collision before file creation. All five new required sentinels are true in
both original raw receipts and summarized receipts:

| Native receipt field | What the executed fixture established |
| --- | --- |
| `custom_policy_excluded` | The actual selected custom policy is absent from restored source |
| `literal_custom_policy_sibling_preserved` | Its metacharacter lookalike sibling remains present and intact |
| `relative_policy_resolved_from_caller_directory` | A relative policy resolves from the caller directory, different from the configured source root |
| `active_output_files_excluded` | The same invocation's raw stdout/stderr files are absent from its backup |
| `restore_output_overlap_rejected_before_creation` | Restore/output overlap fails before creating either output destination |

The [explicit Restic 0.20.0 receipt](../evidence/restic-linux-smoke.json) records
its separate real Linux backup/check/restore path, including literal exclusions
and all five sentinels. Rustic remains the selected default. There is no automatic
backend replacement, repository migration, forgotten-snapshot operation or
implicit prune. See [backend research](BACKUP-RESEARCH.md) for exact commands and
path-resolution semantics.

These synthetic fixtures establish the exercised recovery behavior. They do not
rank compression/backup products or represent the user's actual installation.
Independent file-content comparison does not certify all ACLs, alternate streams,
extended attributes, sparse layout, EFS or complete system-image metadata.

## Causal second-pass repairs

**Bound file hashing by the observed file size.** Previously, an audit hash could
continue reading a file that kept growing. Hashing now reads at most the observed
length plus one EOF-probe byte, rejects truncation or growth, and checks identity
before and after reading. The body buffer remains 64 KiB. Directory enumeration
also checks cancellation. These are bounded-work and correctness fixes; no cold
performance improvement is attributed to them.

**Reject forged allocation accounting before restoration.** The prior executable
accepted a fabricated 1,048,576-byte removed-allocation total in a quarantine
receipt. Totals now must equal the supported accounting derived from the receipt:
current staged-snapshot allocations or authentic 0.1 source allocations. Arbitrary
third totals fail before restore mutation. Authentic 0.1 deleted receipts remain
readable even when allocation changed on rename; compatibility is not obtained
by accepting unconstrained numbers.

**Recover remaining files after unlink but before receipt persistence.** Tests
terminate a process immediately after a real unlink at positions 1, 17 and 33.
Recovery restores all remaining verified entries. An entry with a verified staged
snapshot whose original and staged paths are both genuinely absent becomes
`unavailable`: its whereabouts are unknown, and no deleted-byte or removed-
allocation total is inferred. An independent move-outside-recorded-paths fixture
proves that absence is not treated as deletion. Repeated recovery stays partial
with CLI exit 5; an exact original identity/content that later returns can be
recovered, while a conflicting replacement remains untouched. This does not
recover content that has actually been deleted.

**Exclude actual policies and live output; reject restore/output collisions.**
The prior backup builder only omitted the root default policy, so custom policy
names could enter snapshots. It could also capture its own incomplete output;
a real prior-binary reproduction restored stdout at zero bytes and stderr at
901 bytes. A restore destination shared with an output file was created as a file
before the backend failed. The current CLI passes its selected policy and both
output paths into the reviewed builder. Literal exclusions apply to both
backends, and overlap is rejected before output creation. Existing public builder
wrappers remain available. Current-output exclusions apply to that invocation;
they do not permanently exclude ordinary reports from earlier invocations.

**Make the CLI's accepted operations and first-use path explicit.** Backup help
lists the supported actions. Unknown actions, inappropriate restore arguments and
timeouts outside 1–86,400 seconds fail before policy loading or tool launch.
Missing-policy guidance gives an explicit initialization command without guessing
a development root. Read-only `audit --path .` works without widening destructive
cleanup selectors. The Czkawka catalog matches its actual stdout-oriented `-Q`
audit recipe. Invalid tool-run operations were already rejected by the parser;
the added regression coverage is not a newly fixed production defect.

Restore comparison also avoids two redundant path-index allocations while
retaining complete ordered output and all hash/missing/extra-file checks. This
implementation change does not establish the cause of the cold comparison result
reported below.

## Earlier repairs retained

The historical native Windows run caught an atomic-replacement failure:
destination inspection handles were still open when the target was replaced.
Their lifetime now ends immediately before the rename while source/parent
capabilities and exact target checks remain. The prior native regression tests
covered actual replacement and no-overwrite staging. Both the second-pass Windows-
target compile/lint run and the published help-runtime checkpoint's native
Windows job passed. The publisher still checks the exact final candidate's own
native run at release.

A Linux executable-swap fixture had relied on a distribution utility that became
invocation-name-sensitive. It now uses the compiled native test harness and still
proves that replacing the pathname cannot substitute different executable code.
The protection was not relaxed to make a platform-specific test pass.

Concurrent Linux testing also exposed an immediate process-state assertion after
asynchronous `SIGKILL` delivery. The test observes the exact captured PID for at
most two seconds, requires a terminal/gone state, fails unexpected inspection
errors and records elapsed time. The worker would otherwise run for 30 seconds;
normal completion cannot conceal a failed termination. The production runner was
unchanged by that test correction. Historical native Windows coverage additionally
selected both hardlink leaf names through case aliases and verified complete
inventory, shared identity and content hashes.

Earlier focused regressions for stale policy overwrites, unanchored/glob-sensitive
backup exclusions, receipt trust, CLI failure statuses, scan-budget accounting
across multiple exclusions and cleanup synchronization remain in the current
suite. No failure is hidden by deleting an accepted named test or reducing the
required output.

## Tool review and measured performance scope

The [optimization assessment](../evidence/optimization-assessment.json) records
pinned Shrink Anything, Fast Anything and Rust Anything invocations, Google's
migration-workflow applicability decision, source coverage and local acceptance.
The runtime already uses Rust; unsupported foreign-runtime bridges are not
represented as completed ports. The exact final source-input inventory must be
checked again during release publication.

The final comparison used the exact current executable in **110 complete
processes**: 15 warm pairs and 20 cold rounds containing two runs of each binary,
including identical-program A/A controls. Complete JSON/output-byte equivalence
and immutable source, binary, helper and fixture checks passed. Earlier cohorts
and the rejected read-sizing diagnostic remain separately recorded; the samples
are not pooled to imply a stronger result.

The final warm comparison retained improvements in both wall time and total CPU.
Median wall time was **144.675 ms → 131.080 ms**, and median total CPU was
**144.280 ms → 130.364 ms**. The paired final/baseline cost intervals were
**0.85452–0.96589** for wall time and **0.87130–0.96517** for total CPU
(95% bootstrap intervals), supporting a scoped warm-workload improvement.

The earlier adverse cold system-CPU median signal did not repeat in this final
cohort. Cold wall medians were **983.767 ms → 963.426 ms**, and median system CPU
was **258.111 ms → 237.904 ms**. The protected cold median-resource intervals did
not exclude equality in the adverse direction. Their uncertainty does not prove
exact parity or establish that earlier differences were host/cache noise.

**The cold empirical p99 flag remains disclosed.** With 40 cold observations per
binary, the observed p99 was **1,127.970 ms → 1,183.860 ms**, a final/baseline
ratio of **1.04955**, or approximately **4.96% higher**. Its recorded 95% interval
was **1.00275–1.07790**. Identical-program A/A p99 intervals were also broad:
**0.98260–1.05442** for the first-pass binary and **0.92041–1.08912** for the final
binary. Those controls describe repeatability limits; they do not erase the
adverse observation or establish its cause. The completed independent review
notes that this 40-observation p99 interpolates only the largest two values; a
bootstrap over the observed cohort cannot represent an unobserved upper tail.
Each A/A contrast has 20 observations per label, so its interval is not a
same-resolution equivalence margin for the pooled 40-per-build comparison.
Population-tail regression and population-tail nonregression are both unresolved.
The [tail interpretation](../evidence/tail-interpretation.json) preserves these
limits and the original adverse flag. No universal speedup or blanket cold
nonregression claim is made. [PERFORMANCE.md](PERFORMANCE.md) retains the complete
results; functional acceptance alone does not settle the tail-performance question.

The [stack inventory](../evidence/stack.json) records Rust 1.100.1, Rustup 1.29.3,
selected backup versions, dependency resolution evidence and the bounded shared-
capability review. Cargo's update dry run checks compatible resolutions within
the existing manifest constraints; it is not an assertion about every possible
new major dependency. See [backend research](BACKUP-RESEARCH.md) and the
[CLI integration matrix](CLI-TOOLS.md) for official URLs and actual adapter
coverage. Earlier optional-tool smokes remain explicitly historical evidence.

## Publication and remaining integration scope

**The help-runtime source has passed native and application acceptance.** A
portable release is not established by a local binary, runtime-checkpoint CI,
uploaded Actions artifacts or the existence of a release workflow. At release,
the publisher must independently verify the final candidate's actual native
job steps, Athena application acceptance, archive membership, binary provenance,
source-input hashes and actual live Wiki readback before creating a release.
The attached external release receipt records those final-candidate results when
publication occurs; this runtime record does not assert they have already run.
The cold empirical-p99 observation and its interpretation limits remain disclosed.
Existing release assets and tags must not be overwritten.

Athena remains the owning shared implementation. Project Constellation can consume
the JSON CLI; a GUI, fleet-wide hook rollout and real consumer-host acceptance are
separate work. No actual installation, real user data or deployment location was
changed by these synthetic development tests. Cleanup on Unix still requires
quiescent nonparticipating writers; cooperative locks are not a hostile-writer
sandbox. Windows performance and complete metadata restoration remain outside the
controlled Linux benchmark scope.

The [preserved 0.1.0 release](https://github.com/Herbertofury/Athena/releases/tag/storageguard-v0.1.0)
remains the comparison/rollback baseline. Its historical 51 Linux/42 Windows test
counts belong to that release, not this suite. New Unix proxy bindings may use the
optional `invoked_as` field; preserve the previous policy when reverting such a
binding to a 0.1 executable.

Policy and recovery receipt schema numbers remain 1, but `unavailable` is an
additive recovery state. **Use this 0.2 build or a compatible later restorer for
receipts containing `unavailable`; older restorers may reject them.** Keeping the
schema number does not imply that an older binary understands the new state.

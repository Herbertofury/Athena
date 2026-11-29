# StorageGuard 0.2.0 performance record

Measured on November 29, 2026. This record compares complete operations with the
retained 0.1.0 executable and distinguishes measured Linux behavior from native
Windows correctness acceptance. The runtime remains Rust, CLI-first and on demand.

## Exact final candidate

The final runtime is published at [78f56866](https://github.com/Herbertofury/Athena/commit/78f56866af686df70d141912186f2cfe5ee9fda3), with the same 25 assessed inputs as local
checkpoint `93972cbd2bee3265cf6ad7ba074833552616f224`. Its source manifest is
`f21e9278dd490db68bb87ee2a00b5b252ea56f1aed60d0d1c7ce1e0bc07b6454`.
The preserved local Linux executable is **2,234,104 bytes**, SHA-256
`5b335f65901560151951b7b674f09f273e800311b65d67cd4454279f8ad6fbb3`:
14,440 bytes (0.64%) smaller than the first-pass candidate and 20,352 bytes
(0.90%) smaller than 0.1.0, while retaining the new detailed command help.

The [exact-final record](../evidence/final-performance.json) binds a fresh
129-test Rust / seven-test Python acceptance run and **110 complete comparison
processes** to those bytes. It uses 15 alternating warm pairs and 20 balanced
cold rounds. Cold rounds contain two labels for each build, each invoking the
identical binary and arguments; every label occupies every ordinal position five
times. Complete JSON/stdout equivalence, fixture integrity, source hashes and
identical-label invocation checks all passed. No samples were trimmed or pooled
with the earlier cohorts.

### Verified warm benefit

| Complete restored-tree comparison | First pass | Final |
| --- | ---: | ---: |
| Median wall time | 144.675 ms | 131.080 ms |
| Median total CPU time | 144.280 ms | 130.364 ms |
| p95 wall time | 172.701 ms | 142.830 ms |
| p99 wall time | 176.231 ms | 143.241 ms |

The paired final/first-pass wall-cost ratio is **0.9200**, with conditional 95%
interval **0.8545–0.9659**; total CPU is **0.9231**, interval **0.8713–0.9652**.
Lower cost is better. No protected warm-resource interval is adverse in this
cohort. The median time reduction and paired ratio are different statistics and
are not substituted for one another.

### Cold results and the retained tail observation

Cold round-mean cost ratios were 0.9780 for wall time (interval 0.9220–1.0792),
0.8917 for total CPU (0.8085–1.2175), and 0.8480 for system CPU
(0.7341–1.3033). No protected median-resource interval was adverse, and no added
I/O was observed. The earlier adverse system-CPU result did not repeat; its
[original analysis](../evidence/cold-cpu-followup.json) remains available.

**The original adverse cold-tail flag is retained.** Empirical p99 was
1,127.970 ms for the first-pass build and 1,183.860 ms for the final build: a
4.95495% increase, ratio 1.04955, with the prespecified conditional round-bootstrap
interval 1.00275–1.07790. This is not relabeled as a clean tail result or accepted
through a hidden 5% regression allowance.

The [tail interpretation](../evidence/tail-interpretation.json) explains the
sampling limit. Each build has 40 cold observations, so this interpolated p99
uses only its largest two values. Under an independent continuous-sampling model,
the sample maximum covers the population 99th percentile with probability
`1 - 0.99^40`, about 33.1%. The bootstrap cannot create an unobserved upper tail;
round clustering also prevents assuming independent observations here. This
cohort establishes neither a population-p99 regression nor its nonregression.

The identical-program A/A p99 intervals span 0.98260–1.05442 and
0.92041–1.08912. They describe limited repeatability, but each contrast uses only
20 observations per label, compared with 40 pooled per build in the cross-version
comparison. They are not an equivalence margin and do not cancel the adverse flag.
No host or cache cause is asserted. The accepted claims are the verified
functional changes, smaller executable and measured warm benefit; a universal
speedup or certified cold-tail equivalence is not claimed.

### Rejected causal experiment

A [36-process read-sizing experiment](../evidence/read-sizing-diagnostic.json)
tested whether small read requests caused the earlier cold system-CPU signal.
It did not improve full comparison or tiny-file inventory. Its diagnostic-only
fixed-buffer requests relaxed the one-byte overrun bound; the unchanged strict
bound test correctly rejected that variant. It was reverted. Shipping source
retains the observed-length-plus-one-byte limit, complete hashing, metadata
checks and cancellation. No experimental safety relaxation was adopted.

Across this second review, the 252-process broad comparison, 30-process cold
follow-up, 36-process rejected diagnostic and 110-process final controlled check
remain separate: **428 complete processes** with their original observations.
The prior first-pass campaign remains historical evidence for its own artifact.

## Earlier second-pass measurements before the help refinement

The earlier [public runtime checkpoint](https://github.com/Herbertofury/Athena/commit/37c23c04472e6359ffe2bbd35520349c3af181b9)
contains the same 25 runtime, build, test and helper inputs as the locally tested
checkpoint `453ab750f5e8aacb7bd276e39251bec423eaeb9f`. The measured Linux executable
is **2,228,392 bytes**, SHA-256
`80f2b1356bbfbe2b03752e05f9f0763691220c8569bf685c22e1623f5a68b374`.
It is 20,152 bytes (0.90%) smaller than the first-pass candidate and 26,064 bytes
(1.16%) smaller than 0.1.0. Native CI packages record their own compiler/platform
artifact hashes; these local bytes are not substituted for native Windows proof.

The second pass replaces two redundant `BTreeMap` indexes during restore comparison
with two linear passes over already sorted complete inventories. Report ordering,
all content checks, scan errors and unexpected entries are preserved. It also
bounds file hashing to the observed length plus one growth-detection byte and adds
cancellation checks during directory enumeration. The required hashing bounds and
metadata/identity checks are protected behavior.

The [second-pass aggregate](../evidence/second-pass-performance.json) contains
**252 complete processes**: 15 balanced warm rounds for five workloads and three
builds, plus three file-content-cold rounds for three content workloads and three
builds. Complete JSON, stdout bytes and written reports matched; fixture, policy,
binaries and all assessed inputs remained unchanged. The same existing
8,200-file / 101,761,082-byte fixture was reused.

Warm p50 times are milliseconds. The paired ratio compares the first-pass
candidate with this second-pass candidate; it need not equal the ratio of the
independently reported medians.

| Complete operation | 0.1.0 p50 | First pass p50 | Second pass p50 | Paired speedup over first pass | Paired 95% interval |
| --- | ---: | ---: | ---: | ---: | ---: |
| Flat metadata inventory | 42.80 | 14.20 | 14.10 | 0.997× | 0.951–1.043× |
| Deep metadata inventory | 160.36 | 17.38 | 15.01 | 1.051× | 0.938–1.161× |
| Full hashed inventory | 247.15 | 76.96 | 77.64 | 1.043× | 0.962–1.244× |
| Full hashed inventory to report | 254.18 | 82.33 | 82.12 | 0.986× | 0.958–1.063× |
| Full restored-tree comparison | 450.69 | 143.80 | 134.56 | 1.076× | 1.018–1.133× |

Warm restore comparison has a resolved improvement in this measurement window:
paired speedup 1.076×, with interval 1.018–1.133×. The other warm first-pass versus
second-pass intervals include parity; no additional speedup is claimed for them.
Every warm workload remains substantially faster than 0.1.0. Restore-comparison
peak RSS is effectively unchanged; removing indexes is not evidence of a measured
memory reduction. Aggregate p95/p99, CPU and RSS remain in the linked receipt.

### Cold comparison follow-up

The three-round cold comparison showed an adverse signal: first-pass p50 909.031 ms
versus second-pass 1,036.395 ms. A separately retained, predeclared
[15-pair follow-up](../evidence/cold-comparison-followup.json) completed **30 further
processes**, with full output and input equivalence. Medians were 931.321 ms and
1,007.033 ms; paired speedup was 0.912× with interval 0.821–1.078×. The interval
includes parity, but the repeated slower median is not dismissed as noise.

Median user CPU was close (108.960 versus 107.806 ms); system CPU differed
(179.259 versus 299.063 ms). Every process reported the same input/output block
counts, both builds had equal median minor faults and context-switch counts, and
alternating run order did not remove the signal. Those observations do not identify
its cause. The subsequently completed diagnosis and exact-final controlled check are
recorded above. The strict hashing bound remains in shipping source; no universal
zero-loss performance claim is made from the warm result.

The original and follow-up cohorts remain separate; no samples were discarded,
pooled opportunistically or replaced. The historical first-pass results below are
preserved for their actual binary, not relabeled as measurements of this candidate.
Public evidence contains aggregate distributions and source/artifact bindings;
full raw logs and samples are retained privately with recorded SHA-256 identities.

## First-pass improvements retained

The original inventory repeatedly walked each entry's ancestors and reopened
directories. Deep trees amplified that cost. The scanner now traverses through
verified parent-directory handles and retains at most 64 cached traversal-directory
handles, in addition to the root anchor and transient handles. Eviction causes
a checked reopen; it never drops files, limits depth or omits hashes. Stability
checks still detect directory changes during enumeration. The identity set remains
ordered after an alternative increased memory use on a complete restore comparison.

On Linux, mount identity now uses `statx` on the already verified handle when the
kernel supplies a valid mount ID. The existing `/proc/self/fdinfo` route remains the
fallback, and an unavailable identity still fails closed. Native regressions
compare the observed file/directory results from both routes. This reduces
repeated proc-file parsing without removing mount-boundary verification.

Complete JSON output uses bounded buffered writes. Private recovery journals use
compact serialization without removing fields. A complete initial manifest is
written and flushed before any move. Reversible quarantine/restore moves checkpoint
in groups of at most 16, with explicit phase, handled-error and final barriers.
Recovery reconciles a move made since the last checkpoint using its recorded
identity, original SHA-256 and derived staging path. Every file still receives
policy/lease checks, content/identity verification and namespace synchronization;
every irreversible deletion still receives its own receipt checkpoint. This is
not a universal power-loss transaction guarantee. Before any cleanup mutation, a counting
serialization pass verifies that the full possible completed receipt fits the
reader's existing 64 MiB limit, including diagnostic reserve. Oversized batches
are rejected explicitly; they are never silently truncated or split.

Linux external-process handling waits for pipe/exit readiness instead of repeatedly
sleeping between polls. The leader remains unreaped until descendant cleanup is
complete, so its PID cannot be recycled during group termination. Windows retains
its separate tested process/pipe implementation; Linux process timings do not
establish a Windows speedup.

The release profile uses fat link-time optimization with one codegen unit and
debug-information stripping. Unwinding, symbols needed by the retained build
configuration, functionality, tests and documentation were not removed to make
the executable smaller. The development profile is unchanged.

## Historical first-pass measurements

The [complete comparison receipt](../evidence/performance-comparison.json) records
280 process samples, complete output equivalence and unchanged fixture/source
hashes. Baseline: version 0.1.0, SHA-256
`514011929de216d01801d5b00e2013175f3cfbf04d7fa342f3fc7ef57b0113be`.
Candidate: version 0.2.0 at measurement checkpoint
`1ceb3748e0e96fa13cc10c1d601455926cb49779`, SHA-256
`fdaebb79cdd3dd5c7d57a33abff0ecd4153faaddac3b115a72d7182a63e06aff`.
These are local Linux release-profile binaries; native CI packages record their
own executable hashes and independent recovery acceptance. The first-pass final rebuild preserved that measured executable byte for byte.
The second-pass runtime has its own artifact and measurement record above.

Warm measurements, milliseconds:

| Complete operation | 0.1.0 p50 | 0.2.0 p50 | Median speed ratio | 0.1.0 p95 | 0.2.0 p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Flat metadata inventory | 40.96 | 15.27 | 2.68× | 73.14 | 20.49 |
| Deep metadata inventory | 156.87 | 16.76 | 9.36× | 167.39 | 19.50 |
| Full hashed inventory | 241.91 | 72.12 | 3.35× | 268.81 | 77.63 |
| Full hashed inventory to report file | 251.26 | 78.45 | 3.20× | 278.38 | 97.61 |
| Full restored-tree comparison | 441.64 | 143.42 | 3.08× | 494.92 | 164.39 |
| Actual bound Git probe | 36.62 | 16.83 | 2.18× | 40.53 | 18.40 |
| Catalog startup | 1.29 | 1.29 | 1.00×, within noise | 1.87 | 1.79 |

Catalog startup's paired-speed interval spans 1.0, so no resolved startup change
is claimed. Its complete catalog and output remain present. The other warm rows
have paired bootstrap intervals entirely above 1.0 in this measurement window.
Aggregate p99 observations remain in the public receipt; complete raw samples
remain privately retained under the recorded evidence hash.

For workloads that read all file contents, file-content-cold median times were:

| Complete operation | 0.1.0 | 0.2.0 | Median speed ratio |
| --- | ---: | ---: | ---: |
| Full hashed inventory | 765.67 ms | 488.22 ms | 1.57× |
| Full hashed report file | 722.90 ms | 481.18 ms | 1.50× |
| Full restored-tree comparison | 1,368.98 ms | 942.87 ms | 1.45× |

Warm hashed-inventory median CPU time fell from 241.24 to 71.72 ms, with median
peak RSS falling from 7,774,208 to 5,390,336 bytes, about 30.7%.
Resource use did not improve in every row: restored-tree comparison used 136 KiB
more median peak RSS warm and 124 KiB more cold. Catalog startup used 192 KiB more
median peak RSS, and the Git probe used 124 KiB more. These observations remain
visible rather than hidden behind a universal memory/CPU claim.

The first-pass local executable was **2,248,544 bytes**, compared with 2,254,456 bytes for
the retained 0.1.0 binary: 5,912 bytes (0.26%) smaller despite the added runtime
checks. The separate same-source thin-versus-fat LTO experiment records the
profile-specific size improvement and release-build cost; that percentage must
not be substituted for the 0.1.0-to-0.2.0 size change.

### Complete cleanup and recovery

The [cleanup comparison](../evidence/cleanup-benchmark.json) covers 88 complete
workflows and 220 fresh CLI processes: 11 interleaved pairs for each row below.
Times are the sum of all CLI commands required for that workflow. Controller
time including independent verification, CPU, RSS, I/O and p95/p99 are retained
as public aggregates; the original full sample receipt is retained privately.

| Entire workflow | Files | 0.1.0 p50 | 0.2.0 p50 | Paired median speedup | Paired 95% interval |
| --- | ---: | ---: | ---: | ---: | ---: |
| Plan, quarantine, restore | 50 | 147.38 ms | 80.85 ms | 1.78× | 1.57–1.97× |
| Plan, quarantine, restore | 200 | 593.68 ms | 282.94 ms | 2.13× | 2.05–2.25× |
| Plan, permanently delete | 50 | 146.37 ms | 120.17 ms | 1.23× | 1.14–1.28× |
| Plan, permanently delete | 200 | 605.26 ms | 514.16 ms | 1.20× | 1.14–1.28× |

Paired speedup is the median of matched baseline/candidate ratios, so it need not
equal the ratio of the two independently reported p50 times. Every reversible
sample verifies all staged and restored hashes and exact names/directories.
Deletion samples verify absence of every selected source and staging file and
preservation of directories and protected/unselected sentinels. All samples
compare the persisted complete receipt with the CLI output and preserve policy
bytes. Only deterministic synthetic files are regenerated between deletion runs,
outside the timed commands; no backup or real user data is involved.

Median measured process output blocks fell from 10,776 to 1,104 for the 50-file
reversible workflow and from 154,488 to 9,120 for 200 files: about 90% and 94%
less output. Deletion output blocks fell about 56% and 57%, while retaining every
per-file deletion checkpoint. Complete receipt files are about 27% smaller through
compact serialization; their data fields remain present. These are process I/O
counters, not a claim about physical free space or every storage device.

Memory did not uniformly decrease: the 50-file reversible/deletion cases used
80/120 KiB more median peak child RSS; the 200-file cases used 36/28 KiB less.
The full distributions remain visible in the evidence.

An earlier [measured checkpoint](../evidence/cleanup-benchmark-pre-checkpoint.json)
caught roughly 30% slower cleanup after adding receipt-parent synchronization.
Its additional per-file context switches helped identify repeated receipt flushes.
The final implementation retains synchronization and uses the complete initial
manifest plus bounded reversible checkpoints instead. Abrupt-process-exit and
fresh-process recovery tests cover the gaps between those checkpoints; the slower
intermediate is preserved as evidence, not promoted as a performance win.

### Release profile size and build cost

The [profile experiment](../evidence/optimization-variants.json) compares identical
production source with thin and fat LTO before the final recovery/diagnostic fixes:
2,451,160 versus 2,245,512 bytes, an 8.39% reduction. A focused 100-pair flat-inventory
recheck found a small gain with full output equivalence: p50 15.42 versus 14.84 ms,
paired speedup 1.030×, interval 1.011–1.059×. It resolved an ambiguous shorter trial.

Fat LTO has an explicit release-build cost. One forced product recompilation with
cached profile-specific dependencies took 13.70 seconds thin versus 20.20 seconds
fat, about 6.51 seconds longer. The experiment used the same source and compiler;
it is a single observation per profile, not a cold-workspace build benchmark.
CPU time and peak compiler RSS were lower in those samples, but faster compilation
is not claimed. The everyday development profile remains unchanged.

## Equivalent workload and measurement method

The reproducible harness is [ci/benchmark.py](https://github.com/Herbertofury/Athena/blob/78f56866af686df70d141912186f2cfe5ee9fda3/crates/storageguard/ci/benchmark.py), with the native
Linux [measure_process helper](https://github.com/Herbertofury/Athena/blob/78f56866af686df70d141912186f2cfe5ee9fda3/crates/storageguard/examples/measure_process.rs). It compares the
retained release binary with the final candidate, launches a fresh process for
every sample and alternates baseline/candidate order. Measurements include wall
time, user/system CPU time, peak resident memory, faults and I/O counters.

The fixture has 8,200 regular files totaling 101,761,082 bytes, with flat and
32-level-deep small-file trees, six 16 MiB files across source/restored trees,
Unicode names, empty directories and protected sentinels. Workloads include
command-catalog startup, flat/deep metadata inventory, full hashed inventory,
full hashed inventory written to a report, independent restore comparison and a
real bound Git probe. All command outputs are parsed and compared in full; the
Git subprocess receipt excludes only its inherently varying elapsed time. Report
file contents and fixture hashes are checked too.

The historical first-pass warm measurements use 15 interleaved pairs. Its
file-content-cold measurements use 7 pairs with `fsync` and `POSIX_FADV_DONTNEED` on fixture files before each sample.
This is **file-content cold**, not a reboot or a cold executable, filesystem
metadata or shared-library cache. No privileged system-cache flush was available.
The harness records this scope explicitly. Quantiles are finite-sample p50/p95/p99
observations, not a promise about population tail latency on every machine.

The process helper reads each measured child's own `wait4` resource counters.
Reading the Python launching process's inherited high-water RSS gave misleading
memory figures and was rejected. Work is not sampled, deferred, prewarmed by the
tool, or shifted into a background service.

The separate [cleanup harness](https://github.com/Herbertofury/Athena/blob/78f56866af686df70d141912186f2cfe5ee9fda3/crates/storageguard/ci/benchmark_cleanup.py) performs the entire
plan, apply/quarantine and restore sequence on disposable synthetic files. It
checks staged and restored SHA-256 values, exact file/directory membership,
protected/unselected sentinels, and the persisted receipt against the emitted
JSON. Its results do not authorize cleanup of any real project.

## Optimizer assessments

The [machine-readable assessment](../evidence/optimization-assessment.json)
records exact upstream pins, commands, source digests, supported scopes and results.
Reviewed tools ran inside a registered task worktree under the canonical dev root.

| Tool | Applied route and scope |
| --- | --- |
| [Shrink Anything](https://github.com/EL4CTEO/shrink-anything) | Read-only doctor, scan, executable weight and verification. No destructive `cut`, source deletion or test removal. The report command's missing cut-baseline limitation is recorded instead of inventing one. |
| [Fast Anything](https://github.com/EL4CTEO/fast-anything) | Doctor and actual scan attempt. Its foreign-runtime bridge does not support this native Rust runtime; native causal profiling and complete-workload comparisons supplied the relevant optimization evidence. |
| [Rust Anything](https://github.com/erkamyaman/rust-anything) | Actual native/package analysis. Production code is already Rust. Python is limited to CI and benchmark orchestration; a Rust-to-Rust bridge or a forced rewrite of release plumbing has no measured production benefit. |
| [Google migrate-to-rust](https://github.com/google/skills/tree/10c799ee69bcdb10b82836403d1531bfcc3d9d24/skills/developers/migrate-to-rust) | Reviewed pinned migration workflow. There is no material supported legacy production boundary to port in this change. |

No external agent was given private source, no global optimizer installation was
needed, and no required assessment is represented as a successful migration.
`strace` was attempted for native attribution, but this execution host denied
`ptrace`. No syscall-count claim is based on that failed attempt.

## Rejected approaches and remaining limits

- A hash-based identity set increased restore-comparison peak memory; the ordered
  set was retained. The final measurements use that retained implementation.
- A short link-time-optimization comparison gave an ambiguous flat-inventory
  result. A focused 100-pair comparison resolved that question before adopting
  fat LTO; its output equivalence and measured release-build tradeoff are recorded
  alongside the full final workload comparison.
- Receipt checkpoints still rewrite the complete journal. Large batches therefore
  retain quadratic serialization/write growth across all per-file checkpoints.
  For reversible phases, batching reduces that work by a constant factor;
  irreversible deletion retains per-file checkpoints. Compact JSON and batching
  improve measured work but do not change the asymptotic limit. A journal-format
  redesign would need separate interruption, compatibility and durability proof.
- A very wide single directory still collects and sorts names before visiting
  them. Explicit scan bounds count visited paths, including failures/protected
  entries; they are not a universal bound on enumeration memory.
- Storage metadata, kernel/filesystem behavior, other workloads and hardware affect
  results. These experiments rank neither backup products nor the user's real
  installation. Rustic and Restic evidence here establishes recovery correctness,
  not comparative compression or throughput superiority.
- Linux workload speed and memory measurements do not constitute Windows
  performance measurements. Both platforms must independently pass the release
  profile's functional tests and real Rustic workflow before publication.

The [validation record](VALIDATION.md), [local acceptance receipt](../evidence/local-validation.json)
and versioned release receipt bind correctness and artifact evidence to their
actual source and executable hashes. The preserved 0.1.0 release remains available
for comparison and rollback.

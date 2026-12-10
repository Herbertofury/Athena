# REA ecosystem — December 10, 2026 research intake

Owner-selected discovery source: https://github.com/topics/rea . Primary source README review through GitHub on 2026-12-10. This is a candidate research and implementation goal, not installed tooling, a runtime result, or an exhaustive topic audit. No release pin, license audit, or benchmark has yet been completed.

## Candidates and dispositions

| Candidate | Source-observed role | Initial disposition |
|---|---|---|
| [REA](https://github.com/morluto/rea) | Local MCP and CLI orchestration of existing analysis backends for binaries, Electron/JS, managed code, web and other supported targets; evidence and limitations | P0: qualify on a benign local fixture with Ghidra; preserve existing reverse-engineering tools |
| [rea-games](https://github.com/erkamyaman/rea-games) | Recorded inputs, randomness/time and per-step state or rendering comparisons for deterministic browser-game reconstruction | P0: adapt evidence/first-divergence method to native legacy-game fixtures; no assumption native support exists |
| [rust-anything](https://github.com/erkamyaman/rust-anything) | Record/replay parity gates for Rust ports; original behavior and failures as oracle | P0: compose with existing Athena optimization policy, not a forced rewrite |
| [REAgraph](https://github.com/Graphify-Labs/REAgraph) | Persistent analysis graph and structural build-to-build comparisons; upstream describes early status | P1: evaluate external graph/diff adapter and verify stable identity across versions |
| [REA-Reconstruction-Companion](https://github.com/ShadowSwaps/REA-Reconstruction-Companion) | Evidence-to-behavior-spec, scoped reconstruction planning and validation workflow | P1: review methodology and integrate compatible parts into existing implementation specs |
| [Awesome Reverse Engineering](https://github.com/morluto/awesome-reverse-engineering) | Curated native, managed, format, game and agent tooling reference | P1: research index, not an automatically trusted install list |
| [Awesome-REA](https://github.com/reacher-z/Awesome-REA) | Searchable resource/case/paper catalog and API | P1: on-demand discovery with upstream verification and alias reconciliation |
| [awesome-reverse-engineer-anything](https://github.com/AIshihzong/awesome-reverse-engineer-anything) | Unofficial case index distinguishes verified REA usage from claims | P1: provenance and case-quality checks; do not infer tool use |
 
Related leads linked from rea-games: [craft-anything](https://github.com/storytold/craft-anything), [rea-video](https://github.com/JuneYaooo/rea-video). Verify their own source and applicability before promotion. Keep unrelated topic hits and tools intended primarily to defeat protective mechanisms out of the default installation/qualification set.

## Shared execution contract

- [ ] Inventory existing reverse-engineering, Feature Foundry, Game Remake Forge and Tool Lab capabilities; map the new candidates to their existing owners and pinned contracts. No new parallel application, browser, tracker or knowledge store.
- [ ] For each selected upstream: verify exact release/commit, source/license, dependencies, Windows/Linux and architecture support, CLI/MCP schemas, security boundary and fixture compatibility. Inspect install scripts before executing; pin reviewed versions. Only analyze owned or authorized local software/data; do not collect secrets, bypass access controls or publish proprietary artifacts. Use isolated, read-only source copies and explicit user approval for any environment changes.
- [ ] Qualify REA with a small self-authored native binary and known output, then compare against direct Ghidra. Separate observed code, controlled runtime measurements, hypotheses and unresolved items. Keep input hash, tool pin, evidence reference, reproduction command, expected/observed outcome and confidence.
- [ ] Define portable, versioned evidence records with stable source/build identity, feature/format IDs, fixture rights, hashes, semantic contracts, test results, provenance, unresolved claims and exact next action. Reuse prior evidence; invalidate only on changed source/build or test assumptions. Persist sanitized evidence in existing project systems, not raw proprietary binaries.
- [ ] Evaluate REAgraph structure-based change detection using two known self-authored builds (unchanged behavior, moved symbols, deliberate behavior change). Measure false differences, recall, time, tokens, memory and evidence quality against existing analysis.
- [ ] Adapt deterministic trace/replay: controlled time, RNG, input sequence, state events, output/audio/frame comparison and first divergence; preserve exact scope and tolerances. Compare same complete fixture set, no sampling shortcuts or unsupported 1:1 claims. Expand with edge cases and actual runtime proof. Benchmark zero-loss gains.
- [ ] Use Rust-native core/adapters where appropriate without replacing working backends or requiring Rust ports as a prerequisite. Preserve rollback and capability fallback. Promote only after reviewed source and meaningful independent proof.

## Consumer routing

### GameSync-Next (first priority: Petz and original HyperBowl)
Existing [reverse-engineering research](https://github.com/Herbertofury/GameSync-Next/blob/main/Research/RESEARCH%20Reverse%20Engineering.md), [Petz 5 progress](https://github.com/Herbertofury/GameSync-Next/blob/main/PETZ5_RE_PROGRESS.md), [original HyperBowl reconstruction master](https://github.com/Herbertofury/GameSync-Next/blob/main/HYPERBOWL_ORIGINAL_RECONSTRUCTION_MASTER.md) are authoritative starting points. Preserve extracted/inferred/unresolved distinctions and prior implemented features. Petz: qualify animation timing, ball skeleton, pose/behavior transitions, breeding/genetics, interactions, save/load and format parsing against original local fixtures; carry all existing assets/format coverage without redistribution. HyperBowl: original game only, not remaster authority; resolve open input/force/tick/contact behavior using recorded inputs and original evidence, compare per-tick trajectories, collisions, camera and scoring. Do not mark hypotheses as extracted. Add first-divergence reports and reproducible replay to existing Forge/test paths. Legacy Gamesync should consume proven shared behavior through its existing migration/parity path, not a second reconstruction.

### Mod Workshop
Use existing [Tool Lab research](https://github.com/Herbertofury/Mod-Workshop/blob/main/spec/COMPETITIVE-RESEARCH.md), [tool registry](https://github.com/Herbertofury/Mod-Workshop/blob/main/spec/tool-registry.json), [master specification](https://github.com/Herbertofury/Mod-Workshop/blob/main/spec/MASTER-SPEC.md) and stable requirement IDs. Qualify read-only binary/file-format investigation and reconstruction for authorized mod authoring: plugin/archive records, meshes/materials/animation, scripts, legacy assets, serialization and runtime behavior. Keep source asset bytes immutable and native outputs as validated derivatives; use established game-specific tools as oracles. Connect existing Tool Lab, Asset Discovery and TestGrid rather than introducing a competing studio. Record registry entries only after alias/ID reconciliation; never claim runtime parity from a catalog row.

## Completion evidence
A research entry or issue is not implementation. Record upstream pins, licenses, selected/rejected candidates, controlled fixture results and limitations, then native game/runtime acceptance for actual integrations. Start with the benign REA/Ghidra fixture and deterministic comparison; only then promote the toolchain to consumer projects. Owner-triggered refreshes only; no new background monitoring.

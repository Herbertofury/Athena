# Documentation and release closeout

Athena maintains shared guidance for all participating projects. Documentation is an acceptance activity: describe the real product, walk through its changed workflows, and improve confusing or redundant work without losing accepted functionality.

## How an agent uses the standard

1. Consult the [canonical closeout standard](https://github.com/Herbertofury/Athena/blob/main/guidance/WIKI_CLOSEOUT.md) and the owning project's accepted feature inventory.
2. Use the [feature guide template](https://github.com/Herbertofury/Athena/blob/main/guidance/templates/WIKI_FEATURE_GUIDE.md) to update the affected pages; retain existing useful documentation.
3. Verify instructions against the actual supported app or deliverable. Check redundant steps, duplicate implementations and missing features; repair and retest safe improvements.
4. Publish and verify the required live Wiki, then attach the evidence to the [release checkout receipt](https://github.com/Herbertofury/Athena/blob/main/guidance/PRE_RELEASE_OPTIMIZATION.md). Record blockers honestly.

## Command and evidence checklist

Start from the shipping source and tested build, not a convenient old checkout. Use the project's CLI or supported API. If an operation is missing, add a [CLI-Anything harness](https://github.com/Herbertofury/Athena/blob/main/guidance/CLI_FIRST_EXECUTION.md) over the real backend, then test success, refusal and rollback. Preserve interactive sign-in and the necessary device or visual checks. For an embedded browser, [verify the actual SDK and lock](https://github.com/Herbertofury/Noxviola/wiki/Browser-SDK) before checking the renderer and accounts separately.

Run the applicable Fast Anything, Rust Anything, Shrink Anything and Google migration assessments. Keep only measurable improvements at equal work and equivalent output. Fix what the walkthrough exposes and repeat the affected steps. Publish the changed pages without replacing manual material, then verify live content and navigation against the remote Wiki commit.

From an Athena checkout, try `python -B guidance/tools/portfolio_quality.py --tool ohmyrust --json` for a local route lookup, or `python -B guidance/tools/portfolio_gate.py --help` to check an evidence packet. [Commands, support limits and examples](https://github.com/Herbertofury/Athena/blob/main/guidance/AGENT_TOOL_ROUTES.md) · [Source pins](https://github.com/Herbertofury/Athena/blob/main/guidance/registry/agent-tools.json).

- Use FastSH where the exact command is supported; use ripgrep or ast-grep to locate the implementation.
- Compare Tokenix, context-mode, Semble, CodeGraph, Octocode and Kenning only when they answer a specific question better than the simple route.
- Use OhMyRust for supported Rust diagnostics, Hyperfine for comparable timings and sccache only for measured, bounded local builds.
- CASS, ctx, mcpc and tokscale need scope-specific access checks. No automatic history indexing, agent configuration, uploads or account scans.

## Tooling and shared knowledge

- [Documentation tool routing](https://github.com/Herbertofury/Athena/blob/main/guidance/WIKI_CLOSEOUT.md#4-documentation-tool-routing) covers RAG-Anything, Diagram Design, AFFiNE and lightweight alternatives. If an AFFiNE canvas informs a published workflow, check its linear reading order, exported output and parity with the canonical Wiki.
- [Shared capability coordination](https://github.com/Herbertofury/Athena/blob/main/docs/REUSABLE-PACKAGE-COORDINATION.md) tracks reusable implementations and protects distinct project features.
- [Frontier stack advancement](https://github.com/Herbertofury/Athena/blob/main/guidance/WEB_ACQUISITION_FRONTIER.md) requires current evidence and fix-forward repair before holding eligible older versions.

This page describes the required process. It is not evidence of complete documentation, installed tools, actual application walkthroughs or successful publication across every repository.


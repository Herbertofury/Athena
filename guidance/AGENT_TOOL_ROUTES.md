# Agent tool routes and release evidence

**Start with the operation, not an installation.** Read the owning repository's instructions, active backlog, shipping branch, exact revision and current workflow. Use the smallest supported command that answers the question. A search hit locates code; a source test does not prove that a shipped app, remote account, real device or Wiki works.

## Find a tool

From an Athena checkout with Python 3.11+:

```console
python -B guidance/tools/portfolio_quality.py --tool fastsh --json
python -B guidance/tools/portfolio_quality.py --tool ohmyrust --verify-windows-x64 path/to/ohmyrust.exe --json
python -B guidance/tools/portfolio_quality.py --tool cli-anything --json
```

These commands read [the catalog](registry/agent-tools.json), never install or execute a tool. A matching digest identifies a reviewed file, not its configuration or access to data. Check the upstream URL, pinned source, version, evidence, scope and fallback. Recheck new versions before changing an installed tool. Workstation-specific locations and private receipts belong in the local discovery catalog, not public repositories.

| Need | Route | What to prove |
| --- | --- | --- |
| Repeat a task without taking over the screen | Native command or supported API first, then [CLI-Anything](https://github.com/HKUDS/CLI-Anything/blob/dc7392489222dbcc520817609290755d6dd8b0bb/cli-anything-plugin/HARNESS.md) | The real backend gets the same inputs and preserves behavior. Test help, version, structured output, invalid inputs, exit status and recovery as a subprocess. Do not hide required user consent. |
| Run a short Windows command | FastSH, with the native runner as fallback | Check the exact flags and output. `rg -n left sample.rs` matched native ripgrep in a fixture, but FastSH 1.4.3 rejected `rg --no-config`. Run that case directly; never silently drop a flag. A root option is not an OS sandbox. |
| Find callers or duplicate work | ripgrep for text, ast-grep for syntax | Match the supported grammar and intended paths, then trace the call sites. Preview edits before changing files. |
| Fit a large result into context | Tokenix or context-mode | Compare original errors, identifiers, citations and boundaries. Context compression is not execution isolation. Keep raw evidence available. |
| Understand unfamiliar code | Semble for semantic search, CodeGraph for dependencies, Kenning for Rust navigation, Octocode for supported remote lookup | Compare a small authorized fixture with the exact-search baseline. Don't start watchers or upload private inputs. Kenning's Windows support is unverified. |
| Resume work, inspect a service or measure usage | CASS or ctx for specifically authorized history, mcpc for scoped MCP inspection, tokscale for approved usage data | No implicit transcript indexing, raw mirrors, stored sessions, profile imports or public submission. An executable's presence grants no account access. |
| Diagnose Rust or compare a change | OhMyRust doctor, Hyperfine timing and optional local sccache | Keep stock locked tests and Clippy. Use an isolated diagnostic home and reviewed PATH. Do not register a wrapper, edit global agent settings, turn on remote caching or clear another project's cache. |

For timing, first compare ordinary exit codes, outputs, side effects and failures against the baseline. Use the same binaries, arguments and data on both sides except for the proposed change. For a **warm** comparison on supported systems, replace both paths and use `hyperfine --shell=none --warmup 3 --runs 20 --export-json timing.json "before/app status --json" "after/app status --json"`. Record platform, tool version, distribution and variability, not just the fastest run. Cold-start measurements need independent clean test inputs, not a global cache flush. A valid single timing is not a speedup.

## Audit authorized repositories

Only on an explicit owner-wide review, with GitHub CLI already authenticated for that owner:

```console
python -B guidance/tools/portfolio_quality.py --owner OWNER --workflows --hold HELD-REPO --jobs 2 --json
```

Replace the uppercase arguments, repeat or omit `--hold`, and keep the output **private**. The read-only command paginates repositories owned by the signed-in person. It checks exact default-branch trees and optionally workflow blobs. It fails on incomplete enumeration, missing trees or unreadable workflow blobs. Filenames and literal references are leads, not pass/fail decisions. Check the real release branch, instructions, active holds, direct commands, role and pinned dependencies before changing a repository. Don't commit this inventory or copy one application's assumptions into another.

## Verify a release

Keep the [existing schema-6 receipt and release checks](PRE_RELEASE_OPTIMIZATION.md). Save the packet outside the candidate checkout. For the stronger consistency check, add these fields:

1. `repository` is `owner/name`. Use the precise clean Git `head`, a locally available `baseline`, supported scope, outcome and existing gate evidence. Record the actual artifact and native acceptance independently.
2. In `checks.cli_first`, include `status: passed`, `evidence`, `command` and one `route`: `native_cli`, `cli_anything`, `api`, `headless` or `manual_exception`. An exception also requires a real `gap` and `consent` reference. Report the command used for the reproducible portion and retain separate evidence of the authorized manual step.
3. In `checks.browser_scope`, specify `status`, `evidence`, `reason` and `role`: `sdk_owner`, `embedded`, `extension` or `not_applicable`. For a known host with a genuinely unrelated change, explicitly set `touches_browser: false`. The first two roles require the reviewed Noxviola `source_revision`, `command`, `capabilities`, `fallback`, `disposition` and `runtime_evidence`. [Check the exact core and consumer lock](https://github.com/Herbertofury/Noxviola/wiki/Browser-SDK); do not claim that request validation proves rendering, sign-in or extension support.
4. For each inapplicable core assessment specify the precise reason and a `basis` of `docs_only`, `native_rust`, `no_supported_source` or `no_port_boundary`. A native implementation does not exempt it from Shrink Anything. Keep the original tool outcomes. For a retained optimization, add `workload`, `measurement`, `rollback`, `baseline_sha256` and `candidate_sha256` to `checks.optimization_equivalence`. Hash the complete expected outputs of the fixed workload, not the executable. Non-deterministic output requires a reviewed reproducible comparison before this gate can pass.
5. In `checks.documentation_closeout.publication` set the actual page URL, `wiki_commit` and `pages`, for example `{"wiki/Feature.md":"Feature.md"}`. Include all affected canonical Markdown pages, not just the landing page. The simple verifier compares exact regular Git blobs and checks changed pages under `wiki/` and `docs/wiki/` against the baseline. Keep generated pages with customized navigation under their existing publisher's verified workflow; if a changed page is transformed, require an equivalent reviewed verifier before declaring parity. Repository-only documentation is allowed here only when the host confirms the Wiki is disabled and the existing policy permits it. Use an exact commit link and a specific reason then.

Each applicable core assessment and the CLI and applicable browser checks need a `report_file` (simple JSON filename next to the receipt) and `report_sha256` (lowercase SHA-256 of those bytes). Each report contains the exact `head`, `gate` key, `command`, integer `exit` and nonempty observed `result`; add the matching `tool_version` for each core tool. Scope the reports to the stated revision, avoid raw secrets, and never run commands taken from a receipt. The [subprocess test](tests/test_portfolio_quality.py) builds a synthetic example, then proves that a moved Wiki fails.

```console
python -B guidance/tools/portfolio_gate.py --project path/to/candidate --repository OWNER/PROJECT --receipt path/to/evidence/receipt.json --wiki path/to/verified-wiki-checkout --json
```

The checker reads the exact advertised Wiki HEAD and immutable Git objects without writing or publishing. Omit `--wiki` for the documented, verified repository-only case. Exit 0 means the packet is consistent. Exit 1 means a gate is blocked; 2 means invalid input or unavailable checkout. Never interpret consistency as independent proof of every claim or permission to release. Update [the Wiki and its readback](WIKI_CLOSEOUT.md) whenever a material change affects a user workflow.

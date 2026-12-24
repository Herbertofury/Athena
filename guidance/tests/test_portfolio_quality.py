"""Closeout and read-only route regression tests. No network, account or installed tool is required."""
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import portfolio_gate as gate
import portfolio_quality as quality
from test_release_checkout import HEAD, receipt

TOOLS = Path(__file__).resolve().parents[1] / "tools"
REPO = "example/fixture"


def signed(row, name, root, head=HEAD):
    report = {"head": head, "gate": name, "exit": 0, "result": "fixture completed",
              "command": row["command"], "tool_version": row.get("tool_version")}
    payload = json.dumps(report).encode()
    (root / (name + ".json")).write_bytes(payload)
    row.update(report_file=name + ".json", report_sha256=hashlib.sha256(payload).hexdigest())


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.r = receipt()
        self.r["repository"] = REPO
        for name, row in self.r["core_tools"].items():
            signed(row, name, self.root)
        self.r["checks"]["cli_first"] = cli = {
            "status": "passed", "route": "native_cli", "evidence": "one-shot example",
            "command": "example status --json"}
        signed(cli, "cli_first", self.root)
        self.r["checks"]["browser_scope"] = dict(status="passed", role="not_applicable",
                                                reason="data export only", evidence="fixture")
        self.pub = self.r["checks"]["documentation_closeout"]["publication"]
        self.pub.update(url=f"https://github.com/{REPO}/wiki/Feature", pages={"wiki/Feature.md": "Feature.md"})

    def check(self):
        return gate.verify(self.r, self.root, HEAD, REPO, self.root, self.root)

    def test_live_wiki_must_be_exact(self):
        commit = self.pub["wiki_commit"]
        blob = f"100644 blob {HEAD}\tFeature.md"
        with patch.object(gate, "git", side_effect=[commit + "\tHEAD", commit, "", blob, blob]):
            self.assertEqual(self.check(), [])
        old = blob.replace(HEAD, "f" * 40)
        with patch.object(gate, "git", side_effect=[commit + "\tHEAD", commit, "", blob, old]):
            self.assertIn("differs", str(self.check()))
        with patch.object(gate, "git", return_value="f" * 40 + "\tHEAD"):
            self.assertIn("readback", str(self.check()))

    def test_repository_docs_cannot_override_wiki(self):
        self.pub.update(mode="repository_docs", reason="disabled", url=f"https://github.com/{REPO}/blob/{HEAD}/README.md")
        with patch.object(gate, "api", return_value={"full_name": REPO, "has_wiki": True}):
            with self.assertRaisesRegex(ValueError, "disabled"):
                gate.docs_match(self.pub, self.root, REPO, HEAD, None, self.r["baseline"])
        with patch.object(gate, "api", side_effect=[{"full_name": REPO, "has_wiki": False}, {"sha": HEAD}]):
            with patch.object(gate, "git", return_value=f"100644 blob {HEAD}\tREADME.md"):
                gate.docs_match(self.pub, self.root, REPO, HEAD, None, self.r["baseline"])

    def test_wiki_mapping_cannot_hide_another_changed_page(self):
        commit = self.pub["wiki_commit"]
        with patch.object(gate, "git", side_effect=[commit + "\tHEAD", commit, "wiki/Missed.md\0"]):
            self.assertIn("every changed", str(self.check()))
        self.pub["url"] += "-wrong"
        with patch.object(gate, "git", side_effect=[commit + "\tHEAD", commit]):
            self.assertIn("mapped page", str(self.check()))
        with patch.object(gate, "git", return_value=f"120000 blob {HEAD}\tHome.md"):
            with self.assertRaisesRegex(ValueError, "regular tracked"):
                gate.checked_blob(self.root, HEAD, "Home.md")

    def test_real_cli_with_ephemeral_git_sources_and_no_network(self):
        project, wiki = self.root / "project", self.root / "published"
        # Only the fixture Wiki URL is mapped. All network transports are disabled.
        env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1",
               "GIT_ALLOW_PROTOCOL": "file", "GIT_CONFIG_COUNT": "1",
               "GIT_CONFIG_KEY_0": f"url.{wiki.as_uri()}.insteadOf",
               "GIT_CONFIG_VALUE_0": f"https://github.com/{REPO}.wiki.git"}

        def run(directory, *args):
            return subprocess.run(["git", "-C", str(directory), "-c", "user.name=fixture",
                                   "-c", "user.email=fixture@example.invalid", *args],
                                  env=env, capture_output=True, text=True, check=True, timeout=20).stdout.strip()

        for folder in (project, wiki):
            folder.mkdir()
            run(folder, "init", "--quiet")
            run(folder, "commit", "--allow-empty", "-m", "baseline")
        run(project, "remote", "add", "origin", f"https://github.com/{REPO}.git")
        self.r["baseline"] = run(project, "rev-parse", "HEAD")
        (project / "wiki").mkdir()
        for folder, page in ((project, "wiki/Feature.md"), (wiki, "Feature.md")):
            (folder / page).write_bytes(b"# Tested feature\n")
            run(folder, "add", "--", page)
            run(folder, "commit", "-m", "feature")
        self.pub["wiki_commit"] = run(wiki, "rev-parse", "HEAD")
        self.r["head"] = head = run(project, "rev-parse", "HEAD")
        self.r["checks"]["documentation_closeout"]["documented_head"] = head
        for name, row in self.r["core_tools"].items():
            signed(row, name, self.root, head)
        signed(self.r["checks"]["cli_first"], "cli_first", self.root, head)
        report = self.root / "fixture.json"
        report.write_text(json.dumps(self.r), encoding="utf8")
        cmd = [sys.executable, "-B", str(TOOLS / "portfolio_gate.py"), "--project", str(project),
               "--receipt", str(report), "--repository", REPO, "--wiki", str(wiki), "--json"]
        ok = subprocess.run(cmd, env=env, capture_output=True, timeout=30)
        self.assertEqual(ok.returncode, 0, (ok.stdout, ok.stderr))
        self.assertEqual(json.loads(ok.stdout)["status"], "consistent")
        run(wiki, "commit", "--allow-empty", "-m", "moved")
        blocked = subprocess.run(cmd, env=env, capture_output=True, timeout=30)
        self.assertEqual(blocked.returncode, 1, (blocked.stdout, blocked.stderr))
        self.assertIn("readback", str(json.loads(blocked.stdout)["issues"]))

    def test_report_hash_and_command_binding(self):
        (self.root / "fast-anything.json").write_bytes(b"{}")
        self.assertIn("identity mismatch", str(self.check()))
        self.r["core_tools"]["shrink-anything"]["command"] = "different"
        self.assertIn("command mismatch", str(self.check()))
        self.r["core_tools"]["rust-anything"]["report_file"] = "../log.json"
        self.assertIn("report filename", str(self.check()))

    def test_false_exceptions_and_manual_exceptions(self):
        self.r["core_tools"]["shrink-anything"].update(status="not_applicable", basis="native_rust")
        self.r["checks"]["cli_first"]["route"] = "manual_exception"
        self.assertIn("Shrink Anything", str(self.check()))
        self.assertIn("consent", str(self.check()))

    def test_browser_and_optimization_require_evidence(self):
        self.r["checks"]["browser_scope"].update(role="embedded", source_revision="latest")
        self.r["retained_optimization"] = True
        self.r["checks"]["optimization_equivalence"] = dict(status="passed", evidence="not enough")
        issues = str(self.check())
        self.assertIn("Noxviola", issues)
        self.assertIn("equal output", issues)

    def test_no_release_on_unverified_docs_or_foreign_head(self):
        self.r["repository"] = "different/owner"
        self.assertIn("repository mismatch", str(self.check()))
        self.r["head"] = "2" * 40
        self.assertIn("head must match", str(self.check()))

    def test_unsafe_page_rejected(self):
        for path in ("../Home.md", "/tmp/Feature.md", "bad:name.md", "nested//File.md", "evil.exe"):
            self.assertFalse(gate.page_path(path))

    def test_clean_source_disallows_dirty_or_wrong_origin(self):
        with patch.object(gate, "git", side_effect=[f"https://github.com/{REPO}.git", " M file"]):
            with self.assertRaisesRegex(ValueError, "not clean"):
                gate.repo_head(self.root, REPO)
        with patch.object(gate, "git", return_value="https://github.com/unrelated/owner.git"):
            with self.assertRaisesRegex(ValueError, "origin"):
                gate.repo_head(self.root, REPO)

    def test_real_git_index_flags_cannot_mask_candidate_bytes(self):
        project = self.root / "masked"
        project.mkdir()
        env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull,
               "GIT_CONFIG_NOSYSTEM": "1", "GIT_ALLOW_PROTOCOL": "file"}

        def run(*args):
            return subprocess.run(["git", "-C", str(project), "-c", "user.name=fixture",
                                   "-c", "user.email=fixture@example.invalid", *args],
                                  env=env, capture_output=True, check=True, timeout=20).stdout

        run("init", "--quiet")
        run("remote", "add", "origin", f"https://github.com/{REPO}.git")
        tracked = project / "S decoy with spaces.txt"
        tracked.write_bytes(b"original")
        run("add", "--", tracked.name)
        run("commit", "-m", "tracked fixture")
        expected = run("rev-parse", "HEAD").decode().strip()
        self.assertEqual(gate.repo_head(project, REPO), expected)

        for flag, clear, marker in (
            ("--assume-unchanged", "--no-assume-unchanged", b"h "),
            ("--skip-worktree", "--no-skip-worktree", b"S "),
        ):
            run("update-index", flag, "--", tracked.name)
            try:
                with self.subTest(flag=flag, state="pristine"):
                    self.assertEqual(run("status", "--porcelain"), b"")
                    with self.assertRaisesRegex(ValueError, "unmasked checkout"):
                        gate.repo_head(project, REPO)
                tracked.write_bytes(b"hidden changed bytes")
                with self.subTest(flag=flag, state="dirty"):
                    self.assertEqual(run("status", "--porcelain"), b"")
                    with self.assertRaisesRegex(ValueError, "unmasked checkout"):
                        gate.repo_head(project, REPO)
                    self.assertEqual(tracked.read_bytes(), b"hidden changed bytes")
                    self.assertTrue(run("ls-files", "-v", "-z").startswith(marker))
            finally:
                run("update-index", clear, "--", tracked.name)
                tracked.write_bytes(b"original")
            self.assertEqual(gate.repo_head(project, REPO), expected)

    def test_cli_rejects_duplicate_keys_before_accessing_repo(self):
        p = self.root / "bad.json"
        p.write_text('{"head":"x","head":"y"}', encoding="utf-8")
        result = subprocess.run([sys.executable,"-B",str(TOOLS / "portfolio_gate.py"),"--receipt",
                                 str(p),"--project",str(self.root),"--repository",REPO,"--json"],
                                capture_output=True, timeout=10)
        self.assertEqual(result.returncode, 2)
        self.assertIn("duplicate", json.loads(result.stderr)["error"])


class InventoryTests(unittest.TestCase):
    @staticmethod
    def page(index, more, owner="example"):
        return {"viewer":{"login":owner, "repositories":{
            "pageInfo":{"hasNextPage":more,"endCursor":str(index)}, "totalCount":2,
            "nodes":[{"nameWithOwner":f"{owner}/demo{index}","id":index}]}}}

    def test_real_pagination_not_limit_guessing(self):
        with patch.object(quality, "graphql", side_effect=[self.page(1,True),self.page(2,False)]):
            self.assertEqual([x["id"] for x in quality.owned("example")],[1,2])

    def test_incomplete_repeated_foreign_account_refused(self):
        for pages in ([self.page(1,False)], [self.page(1,True), self.page(1,False)],
                      [self.page(1,False,"other")]):
            with patch.object(quality, "graphql", side_effect=pages), self.assertRaises(ValueError):
                quality.owned("example")

    def test_tree_truncation_and_mismatched_revision(self):
        for response in ({"sha":HEAD,"truncated":True},{"sha":"f"*40,"truncated":False}):
            with patch.object(quality,"api",return_value=response), self.assertRaises(ValueError):
                quality.tree(REPO,HEAD)

    def test_only_actual_files_not_symlinks(self):
        e = {"type":"blob","mode":"100644","path":"apps/cli/main.rs","sha":HEAD}
        found = quality.evidence([e,{**e,"mode":"120000"},{**e,"path":"target/cli/a.rs"}])
        self.assertEqual(found["cli"]["count"],1)

    def test_workflow_reference_not_execution(self):
        e = {"mode":"100644","path":".github/workflows/test.yml","sha":HEAD}
        w = {"oid":HEAD,"isBinary":False,"isTruncated":False,"text":"# ohmyrust\nrun: cargo test"}
        with patch.object(quality,"graphql",return_value={"repository":{"f0":w}}):
            data = quality.workflow_signals(REPO,[e])
            self.assertEqual(list(data["literals"]),["cargo"])
            self.assertNotIn("run:",json.dumps(data))
        with patch.object(quality,"graphql",return_value={"repository":{}}):
            self.assertEqual(quality.workflow_signals(REPO,[e])["unverified"],[e["path"]])

    def test_registry_routes_and_no_implicit_execution(self):
        data = json.loads((TOOLS.parent/"registry"/"agent-tools.json").read_text(encoding="utf-8"))
        expected = {"fastsh","tokenix","context-mode","octocode","semble","codegraph","kenning",
                    "cass","ctx","mcpc","tokscale","ast-grep","ripgrep","sccache","hyperfine",
                    "ohmyrust","cli-anything"}
        self.assertEqual({row["id"] for row in data["tools"]},expected)
        with patch.object(quality, "api", side_effect=AssertionError("unexpected network")):
            for tool in expected:
                item = quality.tool_route(tool)
                self.assertTrue(quality.OID.fullmatch(item["source"]))
                self.assertTrue(item["limit"] and item["fallback"] and item["evidence"])
            with self.assertRaisesRegex(ValueError,"does not match"):
                quality.tool_route("fastsh", Path(__file__))
            with self.assertRaisesRegex(ValueError,"no reviewed"):
                quality.tool_route("kenning", Path(__file__))

    def test_closeout_guide_and_wiki_use_the_same_tool_routes(self):
        guide = TOOLS.parent
        text = (guide / "WIKI_CLOSEOUT.md").read_text(encoding="utf-8").casefold()
        wiki = (guide.parent / "wiki" / "Engineering-Documentation-Closeout.md").read_text(encoding="utf-8").casefold()
        routes = (guide / "AGENT_TOOL_ROUTES.md").read_text(encoding="utf-8").casefold()
        tools = json.loads((guide / "registry" / "agent-tools.json").read_text(encoding="utf-8"))["tools"]
        self.assertEqual(len(tools), len({row["id"] for row in tools}))
        for entry in tools:
            for document in (text, wiki, routes):
                self.assertIn(entry["id"], document)
            for digest in ("windowsX64Sha256", "releaseAssetSha256"):
                if digest in entry:
                    self.assertRegex(entry[digest], "^[a-f0-9]{64}$")
        for document in (text, wiki):
            for label in ("fast anything", "rust anything", "shrink anything", "agent_tool_routes.md"):
                self.assertIn(label, document)
        for script in ("portfolio_gate.py", "portfolio_quality.py"):
            self.assertIn(script, routes)
            self.assertTrue((TOOLS / script).is_file())

    def test_json_entrypoint(self):
        result = subprocess.run([sys.executable,"-B",str(TOOLS / "portfolio_quality.py"),"--tool","ohmyrust","--json"],
                                capture_output=True, timeout=10)
        self.assertEqual(result.returncode,0)
        self.assertEqual(json.loads(result.stdout)["version"],"v0.5.0")


if __name__ == "__main__":
    unittest.main()

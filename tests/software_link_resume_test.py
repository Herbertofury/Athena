"""Exercise durable software-audit receipts without any external network calls."""
from contextlib import redirect_stderr, redirect_stdout
from datetime import datetime, timedelta, timezone
import importlib.util
import io
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from urllib.error import HTTPError, URLError

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/check_software_links.py"
spec = importlib.util.spec_from_file_location("software_links", SCRIPT)
links = importlib.util.module_from_spec(spec)
spec.loader.exec_module(links)

NOW = datetime(2026, 12, 7, 7, tzinfo=timezone.utc)
URL = "https://example.com/product"
OLD = "https://example.org/removed"


def receipt(url=URL, checked=NOW - timedelta(hours=1), **fields):
    return dict({"url": url, "checked_at": checked.isoformat(), "outcome": "reachable",
                 "status": 200, "method": "HEAD", "final_url": url}, **fields)


def write_checkpoint(path, *items):
    path.write_text(json.dumps({"schema_version": 1, "completed": False, "results": items}), encoding="utf-8")


class AuditResumeTests(unittest.TestCase):
    def test_only_current_fresh_and_consistent_receipts_are_reusable(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "report.json"
            good = receipt()
            for invalid in (receipt(checked=NOW - timedelta(hours=24)),
                            receipt(checked=NOW + timedelta(seconds=1)),
                            receipt(checked_at="2026-12-07T06:15:00"),
                            receipt(status=404), receipt(status=True),
                            receipt(method="PUT"), receipt(outcome="network_error"),
                            receipt(final_url="file:///not-public"), receipt(final_url=None),
                            receipt(final_url="http://127.0.0.1/private"),
                            receipt(final_url="https://example.com:99999/private")):
                with self.subTest(invalid=invalid):
                    write_checkpoint(out, invalid, receipt(OLD), None, {"url": ["not", "hashable"]})
                    self.assertEqual(links.read_resume_checkpoint(out, {URL}, NOW), {})
            write_checkpoint(out, good, receipt(OLD), None)
            self.assertEqual(links.read_resume_checkpoint(out, {URL}, NOW), {URL: good})
            write_checkpoint(out, good, receipt(outcome="not_found", status=404))
            self.assertEqual(links.read_resume_checkpoint(out, {URL}, NOW), {})

    def test_corrupt_and_unsupported_checkpoint_reports_fall_back(self):
        with TemporaryDirectory() as tmp:
            out = Path(tmp) / "report.json"
            self.assertEqual(links.read_resume_checkpoint(out, {URL}, NOW), {})
            for invalid in ('{"results":', "[]", '{"schema_version":99,"results":[]}',
                            '{"schema_version":1,"results":{}}'):
                with self.subTest(invalid=invalid), redirect_stderr(io.StringIO()) as stderr:
                    out.write_text(invalid, encoding="utf-8")
                    self.assertEqual(links.read_resume_checkpoint(out, {URL}, NOW), {})
                    self.assertIn("checking current URLs again", stderr.getvalue())

    def test_cli_reuses_partial_success_but_rebuilds_current_references(self):
        with TemporaryDirectory() as tmp:
            catalog, out = Path(tmp) / "catalog.json", Path(tmp) / "checkpoint.json"
            pending = "https://example.com/new"
            catalog.write_text(json.dumps({"applications": [
                {"id": "new-id", "official_url": URL},
                {"id": "pending-id", "official_url": pending},
            ]}), encoding="utf-8")
            fresh = datetime.now(timezone.utc) - timedelta(minutes=5)
            write_checkpoint(out, receipt(checked=fresh, references=[{"app_id": "old-id"}]),
                             receipt(pending, checked=fresh, outcome="not_found", status=404),
                             receipt(OLD, checked=fresh))
            argv = [str(SCRIPT), "--catalog", str(catalog), "--output", str(out),
                    "--official-only", "--resume", "--strict"]
            with patch.object(sys, "argv", argv), patch.object(links, "check_url", return_value=receipt(pending, fresh)) as audit, redirect_stdout(io.StringIO()):
                self.assertEqual(links.main(), 0)
            audit.assert_called_once_with(pending, 15)
            result = json.loads(out.read_text(encoding="utf-8"))
            self.assertTrue(result["completed"])
            self.assertEqual(result["resumed_url_count"], 1)
            self.assertEqual(result["url_count"], 2)
            self.assertEqual(result["summary"], {"reachable": 2})
            self.assertEqual(result["actionable_not_found"], 0)
            result_by_url = {entry["url"]: entry for entry in result["results"]}
            self.assertEqual(result_by_url[URL]["references"], [{"app_id": "new-id", "field": "official_url"}])
            self.assertNotIn(OLD, result_by_url)

    def test_get_network_failure_never_inherits_head_not_found_status(self):
        head_refusal = HTTPError(URL, 404, "HEAD denied", None, None)
        with patch.object(links, "public_url", return_value=URL), patch.object(links, "build_opener") as opener:
            opener.return_value.open.side_effect = [head_refusal, URLError("timed out")]
            result = links.check_url(URL)
        self.assertEqual(result["method"], "GET")
        self.assertEqual(result["head_status"], 404)
        self.assertIsNone(result["status"])
        self.assertIsNone(result["final_url"])
        self.assertEqual(result["outcome"], "network_error")
        request = opener.return_value.open.call_args[0][0]
        self.assertEqual(request.get_header("Range"), "bytes=0-16383")


if __name__ == "__main__":
    unittest.main()

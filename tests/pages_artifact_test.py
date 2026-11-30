import importlib.util
from pathlib import Path
import unittest
from urllib.error import HTTPError, URLError

SPEC = importlib.util.spec_from_file_location(
    "wait_pages_artifact", Path(__file__).resolve().parents[1] / "scripts/wait_pages_artifact.py"
)
pages = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(pages)

NAME = "github-pages-46196150402-2"
ARTIFACT = 15283363835
EMPTY = {"total_count": 0, "artifacts": []}
ROW = {"name": NAME, "id": ARTIFACT, "expired": False}


def listed(*rows):
    return {"total_count": len(rows), "artifacts": list(rows)}


class PagesArtifactTest(unittest.TestCase):
    def test_retry_scope_changes_even_with_same_run_id(self):
        env = {
            "GITHUB_REPOSITORY": "Herbertofury/Athena", "GITHUB_RUN_ID": "46196150402",
            "GITHUB_RUN_ATTEMPT": "2", "PAGES_ARTIFACT_ID": str(ARTIFACT),
            "PAGES_ARTIFACT_NAME": NAME, "GH_TOKEN": "fixture-only",
        }
        request, name, artifact = pages.request_for(env)
        self.assertEqual((name, artifact), (NAME, ARTIFACT))
        self.assertTrue(request.full_url.endswith(f"/runs/46196150402/artifacts?name={NAME}&per_page=2"))
        with self.assertRaisesRegex(pages.ArtifactError, "inconsistent"):
            pages.request_for(dict(env, GITHUB_RUN_ATTEMPT="1"))

    def test_eventual_visibility_and_transient_error(self):
        events = iter([EMPTY, URLError("fixture"), listed(ROW)])
        delays = []

        def fetch():
            result = next(events)
            if isinstance(result, Exception):
                raise result
            return result

        self.assertEqual(pages.wait_for_artifact(fetch, NAME, ARTIFACT, delays.append), 3)
        self.assertEqual(delays, [1, 2])

    def test_stale_wrong_expired_and_duplicate_records_fail_closed(self):
        for payload in (
            listed(dict(ROW, name="github-pages-46196150402-1")),
            listed(dict(ROW, id=15283771949)), listed(dict(ROW, expired=True)),
            listed(ROW, ROW), {"total_count": 0, "artifacts": [dict(ROW, id=15283771949)]},
        ):
            with self.subTest(payload=payload), self.assertRaises(pages.ArtifactError):
                pages.wait_for_artifact(lambda: payload, NAME, ARTIFACT, lambda _: self.fail("unexpected retry"))

    def test_partial_unique_list_is_retryable_but_cannot_deploy(self):
        for gap in ({"total_count": 1, "artifacts": []},
                    {"total_count": 0, "artifacts": [ROW]}):
            with self.subTest(gap=gap):
                events = iter([gap, listed(ROW)])
                delays = []
                self.assertEqual(pages.wait_for_artifact(lambda: next(events), NAME,
                                                        ARTIFACT, delays.append), 2)
                self.assertEqual(delays, [1])
                with self.assertRaisesRegex(pages.ArtifactError, "retry budget"):
                    pages.wait_for_artifact(lambda: gap, NAME, ARTIFACT, lambda _: None, (1,))

    def test_rate_limit_retries_and_denial_stops_immediately(self):
        for status, calls in ((429, 2), (503, 2), (401, 1), (403, 1)):
            def fetch():
                counts.append(status)
                raise HTTPError("https://api.github.com", status, "fixture", {}, None)

            counts = []
            with self.subTest(status=status), self.assertRaises(pages.ArtifactError):
                pages.wait_for_artifact(fetch, NAME, ARTIFACT, lambda _: None, (1,))
            self.assertEqual(len(counts), calls)

    def test_no_visibility_has_a_fixed_finish(self):
        delays = []
        with self.assertRaisesRegex(pages.ArtifactError, "retry budget"):
            pages.wait_for_artifact(lambda: EMPTY, NAME, ARTIFACT, delays.append)
        self.assertEqual(tuple(delays), pages.DELAYS)


if __name__ == "__main__":
    unittest.main()

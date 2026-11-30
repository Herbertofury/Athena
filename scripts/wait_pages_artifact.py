"""Wait for the exact Pages upload to appear in this run's GitHub artifact list."""
import json
import os
import re
import time
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import HTTPRedirectHandler, Request, build_opener

DELAYS = (1, 2, 4, 8, 12)
RETRYABLE_STATUS = {429, 500, 502, 503, 504}


class ArtifactError(ValueError):
    pass


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def is_ready(payload, name, artifact_id):
    rows = payload.get("artifacts") if isinstance(payload, dict) else None
    count = payload.get("total_count") if isinstance(payload, dict) else None
    if not isinstance(rows, list) or type(count) is not int or count < 0:
        raise ArtifactError("Invalid artifact list response.")
    if count > 1 or len(rows) > 1:
        raise ArtifactError("The attempt-specific artifact name is not unique.")
    if not rows:
        # The run index sometimes exposes the count before the file row.
        # Neither an empty nor a partial list authorizes deployment.
        return False
    row = rows[0]
    if (not isinstance(row, dict) or row.get("name") != name
            or type(row.get("id")) is not int or row["id"] != artifact_id):
        raise ArtifactError("Artifact name or ID differs from the current upload.")
    if row.get("expired") is not False:
        raise ArtifactError("The current upload is expired or has no expiry status.")
    return count == 1


def wait_for_artifact(fetch, name, artifact_id, sleep=time.sleep, delays=DELAYS):
    for attempt in range(len(delays) + 1):
        try:
            if is_ready(fetch(), name, artifact_id):
                return attempt + 1
        except HTTPError as error:
            if error.code not in RETRYABLE_STATUS:
                raise ArtifactError(f"Artifact listing failed with HTTP {error.code}.") from None
        except (URLError, TimeoutError):
            pass
        if attempt < len(delays):
            sleep(delays[attempt])
    raise ArtifactError("The current upload did not become visible within the retry budget.")


def request_for(env):
    # GitHub Pages on github.com; never forward the token to a redirect or override origin.
    repo, run, attempt, artifact, name, token = (
        env.get(key, "") for key in (
            "GITHUB_REPOSITORY", "GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT",
            "PAGES_ARTIFACT_ID", "PAGES_ARTIFACT_NAME", "GH_TOKEN",
        )
    )
    if (
        not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo)
        or any(part in {".", ".."} for part in repo.split("/"))
        or not all(re.fullmatch(r"[1-9][0-9]{0,19}", value) for value in (run, attempt, artifact))
        or name != f"github-pages-{run}-{attempt}" or not token
    ):
        raise ArtifactError("Missing or inconsistent Pages upload identity.")
    query = urlencode({"name": name, "per_page": 2})
    return Request(
        f"https://api.github.com/repos/{repo}/actions/runs/{run}/artifacts?{query}",
        headers={
            "Authorization": f"Bearer {token}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    ), name, int(artifact)


def main():
    try:
        request, name, artifact_id = request_for(os.environ)
        opener = build_opener(NoRedirect())

        def fetch():
            with opener.open(request, timeout=5) as response:
                payload = response.read(65537)
            if len(payload) > 65536:
                raise ArtifactError("Artifact list response exceeds the size limit.")
            try:
                return json.loads(payload)
            except (ValueError, UnicodeError):
                raise ArtifactError("Artifact list response is not valid JSON.") from None

        checks = wait_for_artifact(fetch, name, artifact_id)
    except ArtifactError as error:
        raise SystemExit(str(error)) from None
    print(f"GitHub lists Pages artifact {name} ({artifact_id}) after {checks} check(s).")


if __name__ == "__main__":
    main()

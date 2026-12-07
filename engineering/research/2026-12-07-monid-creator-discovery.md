# Monid Free Social API: creator discovery intake
Date: 2026-12-07. Decision: **pilot candidate**, not an installed service or verified live adapter.

The [HermesWatcher lead](https://x.com/HermesWatcher/status/2130009720098566345)
points to the [founder's launch announcement](https://x.com/shengkunye/status/2130008191815864408).
The [launch catalog](https://freeapi.so/) lists 17 routes for Reddit, TikTok and
YouTube [MONID001]. The stated social allowance is 50 requests per hour and 200
per UTC day, shared across the three platforms, with 300 requests per day across
all free tools. Empty results are advertised as non-counting; a local safety
budget should still count attempts. These limits and the published route list
were observed, not exercised. X, Instagram, Jev scoring, paid overflow and the
general extraction catalog are not part of this pilot.

## One acquisition adapter, several uses

| Owning lane | First useful job | Preserve |
| --- | --- | --- |
| Athena | Find public channel/video leads for a creator or topic; surface original links in Research and transcript evidence in Learning only when permitted. | Distinguish video uploader, referenced creator and publisher. Missing captions are unknown, not evidence of no mention. |
| Universal Scraping Engine | If a qualified pilot succeeds, own one optional Rust HTTP adapter behind the existing acquisition boundary. | Network off by default. Pin reviewed route/schema pair; no open-ended paid tool selection or credential sharing. Do not use Monid output to build a substitute for Monid or its providers. |
| Modding-Knowledge / Creator Continuity | Review candidates for creator-owned social channels and project mentions. | Use platform-scoped IDs and timestamped evidence. Accept explicit creator links or independently corroborated attribution; never union accounts just because handles match. |
| ModHunter / MO2R / Enderloom / GameSync | Consume verified creator/project links and select relevant public posts. | No changes to installation, update, mod-source or retention behavior. The existing MO2R implementation hold remains. |
| Profit Nova | Optional research into public niche trends and licensed collaboration leads. | No outreach, people enrichment, ingestion of raw engagement dossiers, clip reuse or automatic monetization. |
| INTA / Noxviola | Consume relevant public source links only when a task calls for them. | Do not ship a new connection, collect browser activity, or treat this as a web-crawler replacement. |

Search first, fetch detail second, request a transcript only for selected videos
with a legitimate use. Review official/public creator links before reconciling
accounts. Pass canonical source URLs, source-scoped identifiers and checked-at
timestamps through the existing shared evidence path. Reviews must not turn search
ranking into verified ownership, or empty/denied/rate-limited responses into
“creator inactive.” Where retention or indexing rights are not verified, retain
only the research decision and original reference, not the returned social data.

## Acceptance and cost boundary

The public docs describe keyed HTTP discovery/inspection/execution [MONID002].
The pinned upstream repository describes itself as the connector layer and is
MIT-licensed [MONID004]. That license does not grant API access, rights to
returned content or a self-hosted equivalent of the free service. The terms
limit storage to provider terms and restrict building substitutes [MONID003].
Do not export or persist provider results, comments, transcripts, or profile
fields until endpoint-specific retention and use terms are checked. Do not send
private inputs, credentials, or personal profiles for enrichment.

Before enabling a live adapter:

1. Use an owner-authorized account and a scoped secret in the normal local secret
   store. Inspect each exact listed free route for method, schema, price and
   purpose. If any is missing, paid or changed, stop that route. A listing slug is
   not proof of its HTTP method or request/response shape.
2. First run only three public discovery calls on an owner-approved public
   reference (one per platform), under a separate zero-spend configuration. Cap
   the pilot at 3 requests; any broader pilot should stay well below upstream
   hourly/daily limits, using a shared budget rather than per-app retries. Do
   not enable payment, purchase overflow, or install the general MCP skill for
   this workflow. Stop on auth, throttle, malformed data or nonzero price.
3. Compare returned source URLs and platform IDs with the public platform or
   existing authorized acquisition path. Use explicit unavailable/empty/error
   states, and test ambiguous same-handle matches, quota exhaustion, schema drift
   and zero spend before turning any pilot into a production dependency.

Status: exact lead, listed coverage, launch quotas, HTTP interface, connector
source and service terms reviewed. No key, account creation, paid calls, data
imports, or live requests made against the authenticated API.

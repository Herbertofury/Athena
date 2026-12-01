# Roguelike & Card Game Radar — 2026-12-01

## Sparrow Warfare — ADAPT / bounded prototype

Release: December 1, 2026, NEON AURELIUS. Official Steam storefront confirms availability; developer launch note mirrored by SteamDB confirms release. The March 6 demo already established the core loop; today's commercial build is new, not the invention of the core mechanic. The demo offered two characters and half of normal progression plus daily challenges. The launch store describes six biomes, three named Ways (Fire, Song, Water), 150+ wildtiles and 100+ birds. The old demo mentioned a planned fourth Way; do not claim it shipped without verifying it.

Primary sources:
- https://store.steampowered.com/app/3473440/Sparrow_Warfare/
- https://steamdb.info/patchnotes/27031654/ (developer launch announcement mirrored)
- https://store.steampowered.com/app/4396770/Sparrow_Warfare_Demo/
- https://neonaurelius.com/

The official store describes three-tile combinations, liberated birds providing in-combat rewards, and wildtiles driving synergies. The developer-linked collaborative manual supplies more specific detail (corroboration, not independent runtime proof):
- https://sparrowwarfare.wiki.gg/wiki/Tips_(not_only)_for_Beginners
- https://sparrowwarfare.wiki.gg/wiki/Wildtiles

The most useful pattern is a coupled draw/encounter clock and deferred reward economy. The manual says enemies are in the draw pile, so cycling/discarding to seek a better hand also brings threats forward; rescued followers can be retained between levels or redeemed for rewards, with temporary buffs that change future reward bundles. Unlike unconditional between-room drafting, the player trades immediate deck consistency, threat pacing and when to cash in rewards. Three-piece same-suit/wild combinations give it a compact tactical grammar. These details are corroborated by the developer-linked manual; confirm them in the shipped build before implementation.

Evidence: demo storefront reported 32/32 positive reviews; launch storefront showed only two reviews, no aggregate rating. Developer reports thousands of demo play hours; not independently audited. No hands-on play or engine source inspection. Windows 10 x64/SSE4.2/Vulkan 1.0, macOS (Metal 3 listed), 2 GB RAM, 600 MB storage per store; engine unverified. Store lists mouse-only and untimed input, color alternatives, camera comfort, volume controls and save anytime in retrieved listing. Proprietary game; no reuse license established. Independently implement general rule ideas; no artwork, card names/text, music or code imported.

## Existing baseline and consumer links

Compared against Athena main a2e0d37eacff76f7ff069037385c0e0e1ffa6de8, docs/GAME-SYSTEMS-EXCHANGE.md and shared registry. GameSync 23-module GPL intake is existing card-engine foundation; extraction and two compatible host acceptances remain open. Do not make a duplicate engine or claim runtime parity. Extend the existing deterministic card rules and run bridge with an optional encounter-bearing draw stream and a redeemable reward-token adapter. Check prior Nov 29 ordered effects and Nov 30 fusion research; this is distinct because it changes threat arrival and reward timing, not effect fusion or enemy counter logic.

| Consumer | Decision | Application |
|---|---|---|
| [GameSync](https://github.com/Herbertofury/Gamesync) / [Next](https://github.com/Herbertofury/GameSync-Next) | Prototype first | Optional single-player expedition deck with threat entries in seeded draw stream, redeemable encounter trophies and time-limited reward modifiers; existing deck/hand/discard preserved. |
| [INTA](https://github.com/Herbertofury/INTA) | Adapt | In a simulated educational card mode, draw activity exposes threat events; earned defensive resource tokens can be reserved for later turns. Never execute actual security commands. |
| [JetSetCraft](https://github.com/Herbertofury/JetSetCraft) Rival Rush | Research | Optional side-contract reward timing between arenas; keep six-room seeded run, existing upgrade drafts and receipt authority. No deck requirement. |
| JetSetCraft Adventure | Research | Optional shrine/expedition challenges only, not traversal or core combat replacement. |
| [Modhunter](https://github.com/Herbertofury/Modhunter) Siege | Skip core combat conversion | Preserve real-time hero builds; only research optional between-wave reward timing. |
| Modhunter Atlas Campaign / Shiverfell | Adapt selectively | Deferred expedition trophies and encounter-pressure rules in optional tactical challenges, not mandatory campaign deckbuilding. Chronicle remains authoritative; game rewards never mint verified maintenance Forge Sigils. |
| [CrownFold](https://github.com/Herbertofury/CrownFold) | Research | Optional reserve/claim timing for expedition rewards; no forced draw/hand mechanic in RTS or research loadouts. |

## Prototype acceptance

Use typed, data-only threat entries with stable IDs, separate player-card and encounter-entry ownership; explicitly define draw, reveal, resolve, discard and reshuffle semantics. Same seed/ruleset/action log yields same outcomes. Do not reveal hidden entries via UI previews. Persist unclaimed token IDs, expiry/carryover policy, reward modifiers and RNG state; claim consumes token atomically and idempotently, including reload/replay. Preview uses the same deterministic rule evaluator without mutation or RNG advancement. Bound modifier stacking and trigger chains; test empty piles, concurrent claim/reload, expired modifiers, reward ordering, runaway cycling and deck/encounter conservation. Run seeded balance fixtures comparing baseline and prototype. Preserve visible threat-pressure indicators, keyboard/controller access, untimed decision option and readable reward explanations. Event-driven rule resolution; benchmark complete draw/claim workloads and frame/input tails versus unchanged host; no background polling or fidelity cuts as optimization. Rust-first only where compatible and equivalent behavior proven; no new heavyweight engine dependency. Research only until a playable build and consumer acceptance.

## Other screened releases — no promotion

NARNOK early access v0.3 launched today: candy groups can stick and move/draw together; adjacent to existing fusion/composition research, only one demo review found. Collapsle's score attack and configurable difficulty are interesting, but match-three synergy is not a clear new gap and strong reception was not established. Cinderwake has a documented Rust/Macroquad native/WASM prototype, useful accessibility and capture techniques, but its documented substantial rounds date October 6–8; Nov 30 SteamDB build has no release notes. Not a qualifying new major update. Slay the Robot fork does not establish a substantial new upstream release. No further alerts.


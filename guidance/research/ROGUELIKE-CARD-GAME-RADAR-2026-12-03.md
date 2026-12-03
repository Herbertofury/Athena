# Roguelike & Card Game Radar — 2026-12-03

## CitaDrill — ADAPT / bounded prototype: mobile expedition logistics
Studio Moka / CobraTekku Games. First commercial release December 3, 2026; Xbox's current new-release listing confirms availability. Nintendo and PlayStation list December 3, and the developer announced this date November 12. Steam storefront snapshots still show prerelease text from before launch; PC purchase state not independently verified. The moving-city mechanic predates launch (demo November 14, 2025; substantial demo updates July 16 and October 19, 2026). No claim that the mechanic was introduced today or that all launch changes are known.

Primary sources:
- https://www.xbox.com/en-US/games/store/_/9PDZB0NQNJLX (publisher description)
- https://www.xbox.com/en-us/games (current new-release list)
- https://news.xbox.com/en-us/2026/11/27/next-week-on-xbox-new-games-for-november-30-to-december-4/
- https://steamcommunity.com/app/3465440/allnews/ (developer updates)
- https://store.steampowered.com/app/3465440/CitaDrill/
- https://store.steampowered.com/app/4163460/ (playable demo and requirements)
- https://store.playstation.com/en-us/concept/10020726
- https://store-jp.nintendo.com/item/software/D70010000136273
Corroboration: https://steamdb.info/app/3465440/mods/ (Unity detected, exact version unknown); https://allthings.how/citadrill-demo-trailer-shows-a-roguelite-city-builder-inside-a-giant-drill/ (trailer analysis; interior module dependencies and staffing).

### Mechanic and value
The base itself is the vehicle: steer a moving drill through resource-bearing terrain and environmental hazards, construct modules in limited interior space, allocate workers to stations, and fend off enemies. The next route affects resource income and hazards; the current module layout and staffing affect which routes the expedition can afford. Acquired blueprints expand the build vocabulary. The unusual reusable element is the reciprocal coupling of route, mobile infrastructure and crew allocation, rather than another passive-stat draft or ordinary escort.

### Evidence and constraints
Steam demo snapshot (retrieved December 3, crawled earlier) reports 83% positive from 43 reviews, 88% of 25 recent reviews; another older snapshot shows 78% of 19. No trustworthy full-game review aggregate yet. Not hands-on tested. Windows store lists 2 GB RAM, 2.5 GHz CPU, 1 GB dedicated GPU, DirectX 11, 1 GB storage; Steam client requires Windows 10+. Unity is detected by SteamDB; exact runtime version unverified. Xbox Series X/S, PS5, and Switch listings exist. Nintendo lists touch input and PS5 lists basic subtitles, not a comprehensive accessibility assessment. Proprietary commercial game; no code, artwork, audio, module names or authored layouts are licensed for redistribution by the evidence retrieved. Independently author rules and content. No Unity dependency is proposed.

### Consumer routing and baseline comparison
- [CrownFold](https://github.com/Herbertofury/CrownFold/blob/main/src/war.mjs) — ADAPT, first prototype. Existing startWarExpedition/stepWarExpedition implements timed escort, salvage and spire objectives, with convoy HP, movement toward base, nearby friendly/enemy units and supply rewards. Extend a separate optional expedition profile into a mobile supply bastion with limited staffing and resource/route tradeoffs; reuse actual escort and logistics state, not another combat engine. Keep Fold/Echo and main RTS identity. Current source blob 22c39831a339d2f31f83707c46eb9c97e008ac76.
- [Modhunter Shiverfell](https://github.com/Herbertofury/Modhunter/blob/main/docs/Shiverfell_Chronicles.md) — ADAPT after first host: optional one-life caravan expedition with warmth, supplies, repair and crew station choices. Existing world survival, crafting, rift, Ironman and save scope remain intact.
- [Modhunter Atlas Campaign / Siege](https://github.com/Herbertofury/Modhunter/blob/main/mo2_update_arsenal/web/siege.js) — RESEARCH optional Atlas regional convoy contract; SKIP changes to base Siege combat. Existing Atlas contract/mastery progression and hero upgrades remain. Source blob 433dc5c1dbbbb71801b567a2055b2f37b1ddc0ff. Game-only outcomes must not mint verified MO2 Forge Sigils.
- [JetSetCraft Adventure Mode](https://github.com/Herbertofury/JetSetCraft/blob/main/docs/modes/ADVENTURE_DIMENSION_ARCHITECTURE.md) — RESEARCH optional supply-train challenge only after native isolated dimension entry/return and traversal/boss acceptance. Never affect original worlds or Rival Rush.
- [JetSetCraft Rival Rush](https://github.com/Herbertofury/JetSetCraft/blob/main/src/main/java/com/herberto/jetsetcraft/rush/RushCircuit.java) — SKIP core changes; existing server-owned six-room route and rewards are not a city simulation. Optional future escort contract can consume shared objective fixtures if useful.
- [Athena Engine Foundry](https://github.com/Herbertofury/Athena/blob/main/docs/ENGINE-FOUNDRY.md) — RESEARCH contract inside existing roguelite/encounter capabilities, no parallel engine and no change to card engine. Existing source intake is GPL-3.0-or-later; respect its package licensing and do not assume all consumers are compatible.

### Bounded proposed integration (not implemented)
Use existing encounter/run/save envelopes; define a mobile-objective profile with route segment IDs, resource deltas, station capacities and assignment IDs, module dependencies, hull state, legal reassignments and extraction conditions. The host owns movement, physics and presentation. Shared fixtures must demonstrate conservation of workers/resources, reachable mandatory exits, deterministic same-seed/same-action replay and recovery from save/reload. Resource production and module effects update only on relevant simulation steps or changed inputs; no idle polling. Benchmark real complete workloads, p95/p99 tick/frame time and memory against unmodified host, with no feature/quality loss. Provide accessible station list and route forecasts in addition to spatial UI; no color-only signals, keyboard/controller/touch alternatives where supported, adjustable pace or pause where compatible, readable risk and resource deltas. Compare a staffed expedition against an existing escort for meaningful decisions and playtest before promotion. No mandatory changes to existing modes. Share contracts/fixtures first; require two compatible real host acceptances before canonical code promotion.

### Other screened findings (no alert)
System 21: December 2 launch and visible draw queue manipulation with suspicion budget; overlaps recent ordered-effect/card mutation and draw-pressure research; defer pending stronger distinct consumer case and quality evidence. https://systemforge-studio.com/system-21/
BloodRush 1.0: December 3; final weapon/boss and content, pressure via draining health and execution healing predates launch; no compelling new portable subsystem beyond existing combat/pressure studies. https://steamcommunity.com/app/2471390/allnews/
Dinghai: launch announcement December 3 UTC, Steam date December 2; dual weapons and conditional evolution overlap existing drafts and build synergies. https://steamdb.info/patchnotes/27090284/
Slay the Spire 2 November 30 newsletter recaps November 12 opt-in beta modes and earlier main update; not a new December release. https://megacrit.com/news/2026-11-30-neowsletter-issue-28/
For The Warp: Void Echoes console edition December 3, underlying DLC released April 15, no new mechanics verified. https://store.steampowered.com/app/4094710/
Pop Cards Godot template December 1 and Unity/Unreal commercial card framework November 30: public marketing/asset listings do not establish compatible licensing, source quality or real consumer benefit beyond Foundry's intake; no adoption. https://y1uda.itch.io/pop-cards-template ; https://cobaltgraphics.itch.io/card-game-deckbuilder-framework

Evidence level: research only. No gameplay code, assets or consumer repos modified; no runtime tests, benchmarks or hands-on game tests. Registry references are research links, not implementation claims.

# Five product experience pillars

Owner directive for every repository, app, site, extension, game, installer, CLI and user-facing documentation. Apply the five gates independently to material changes. This extends, rather than replaces, the [Design Quality Standard](DESIGN_QUALITY_STANDARD.md), accepted functionality, applicable security and compatibility, or [zero-loss optimization](PRE_RELEASE_OPTIMIZATION.md).

For each affected surface identify the tasks users actually came for, their point of entry, constraints and tested exit states. Name a specific check and keep evidence for **each** pillar. Use the [receipt example](templates/FIVE_PRODUCT_EXPERIENCE_RECEIPT.json) and run `node scripts/check-product-experience.cjs --release path/to/receipt.json`. This receipt is required wherever this rule is adopted; it is not evidence by itself or an automatic audit of other repositories.

## 1. Usability: Can I use it without fighting it?

- Use clear task language, predictable controls and honest states. Support keyboard, touch, accessibility preferences and relevant device size/zoom; use equivalent CLI or documentation checks where appropriate.
- Protect user data and context: validation stays near the field, failed steps are recoverable, destructive steps have a clear consequence and a real undo/recovery path when possible. Preserve error and success feedback; never require looking at movement, color or sound alone.
- **Acceptance:** prove a first-time user can finish the main flow and recover from one representative mistake on supported entry points. Record viewport or terminal, input method, accessible names/focus (where relevant) and the actual completed outcome.

## 2. Usefulness: Does it solve something users actually need?

- Identify the real job, not a count of screens or features. Prefer the existing strongest verified implementation where it fits. Show accurate actionable data, explain uncertainty, and give users the right next step using the information the product already has authority to use.
- Surface related work that saves a return trip: source links, status, prerequisites, contact methods, job continuation and changes worth acting on. Give a real result; neither a decorative control nor an unconnected integration counts.
- **Acceptance:** execute one realistic fixture or authorized workflow through to the promised result; compare required data/feature coverage against the accepted prior flow. Mark missing and unavailable information clearly.

## 3. Interactability: Can I explore and act directly?

- Give relevant content meaningful actions: open a source or detail, inspect an object, drill into evidence, search/filter/sort, mark progress, adjust or undo. In a guide or game these can be optional, animated discoveries. In a terminal, use predictable arguments, actionable output and usable exit status. Distinguish clickable actions from static labels.
- Keep interactions where the relevant person, mod, record, image or object appears rather than in a separate generic control center. Preserve direct URLs, keyboard alternatives, user control of motion/sound, and ordinary navigation if an enhancement is unavailable.
- **Acceptance:** exercise actual interactions using the appropriate input alternatives; verify changes, link destinations, focus restoration and teardown. Do not count hover-only hints, fake buttons, decorative motion or a screenshot as functional coverage.

## 4. Helpfulness: Does it guide me when I’m unsure or stuck?

- Give contextual help at the moment it matters: descriptions, examples, next steps, source references, visible error recovery, and direct human escalation where available. Distinguish suggestion, evidence, uncertainty and completed action. An assistant explains its capability and avoids guessing when the input fits multiple outcomes.
- Offer help without interruptions or forced detours. Respect opt-in for agents, narration and animation around focus-sensitive work. Start no optional worker when off, stop when dismissed, and keep help available without an account or enhancement when the task allows.
- **Acceptance:** verify actionable help for a confused first-time user, an error/uncertain case and any relevant no-network/no-agent fallback. Test the action that help points to. For optional runtimes, prove off-state and cancellation as separate findings.

## 5. Instant access: Can I find or do what I came for immediately?

- Put frequent and urgent actions and the essential status at the first useful screen, command entry, or obvious direct shortcut. Do not bury them under nav groups, bottom-of-page decoration, account walls, popups, or waits for unrelated work. Advanced controls can be disclosed where relevant; required steps and consequences must remain visible when they matter.
- Avoid repeated input, avoid rebuilding data just to show status, and keep expensive work off the interaction path. Be honest about operations that take time: acknowledge immediately, show real stage/progress, allow cancellation/return when appropriate, and preserve exact output.
- **Acceptance:** record the first visible action, steps to the result, and an equivalent-work path timing or other meaningful performance evidence appropriate to the surface. Protect the approved existing baseline; explain unavoidable waits without inventing universal latency claims. If a shortcut is shown, prove that it reaches the promised action.

## Cross-project adoption

| Surface | Required product-specific example checks; expand when needed |
| --- | --- |
| INTA customer site | Contact and service actions visible immediately on a phone; original interactive clues; real agent menu and fallback; a requested time is not a confirmed booking. |
| INTA Desktop / Mobile / Rescue | The next repair step and live status remain accessible during work; portable local paths; mascot completely dormant until clicked; pause, quit and offline recovery keep repairs independent. Each host needs separate evidence. |
| Mod managers and shared mod catalogs | Find an installed/project version from a realistic loadout; inspect requirements, conflicts and sources without leaving the list; report uncertain coverage and actionable update recovery. |
| GameSync and other games | Reach play, current objectives or accessibility settings from the first appropriate surface; keyboard/controller/touch as supported; interactive narrative and mascots never obstruct basic play or help. |
| Athena, developer tools and CLIs | Reach the in-scope knowledge/action from search or CLI help; truthful verified output, provenance and copy/export; show recovery from invalid inputs; no private-to-public leakage. |
| Personal libraries and dashboards | Search or filter fast, inspect media and correct links, useful empty states, clear privacy and personalization, no blocking decoration. |
| Other repository, wiki or installer | Name the audience and three primary tasks; cover install/start/repair or navigation as applicable; record each pillar even if one specific type of evidence does not apply. |

Pin the canonical standard in project guidance and adapt the local examples without forking the rule. Run the receipt check for each changed product surface. In review a blocker stays visible; a release cannot pass a blocked applicable pillar. A genuinely inapplicable check must have a reason, not a blanket exemption for an entire portfolio. The matrix is an adoption plan, not a claim that any unrelated repository was edited or already complies.

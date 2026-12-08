# Game assets and animation: separate the gates

A concept image proves an artistic direction, not topology, animation, collision, export or gameplay correctness.

1. Establish source identity and intended behavior.
2. Validate geometry, pivots, scale, sockets and swept motion.
3. Define ownership transitions for held props and interruption recovery.
4. Keep confirmed gameplay events authoritative for effects and resources.
5. Validate export and resource loading in the target engine.
6. Test native gameplay, networking, saves, performance and visual quality.

Use a representative vertical slice before scaling the pipeline. Preserve earlier concepts as alternates and keep art acceptance separate from implementation acceptance. Test normal hands and proportions rather than shrinking a character to hide clipping. Numerical samples are not continuous collision proof; inspect interpolation/extrema and the real game camera.

An interchange format does not specify all runtime behavior. The glTF registry/specification describes asset delivery and animation data; playback policy, interruption, gameplay timing and engine integration still require an application contract. [A01](sources.md#a01)

Profile CPU, GPU and IO separately. Godot's optimization guidance distinguishes continuous low throughput, intermittent stalls and load-time delays; a single FPS average can hide the problem the user actually sees. [A02](sources.md#a02)

## Research backlog

Engine-specific import/export compatibility, material/texture budgets, mesh compression, animation retargeting, GPU-driven rendering and accessibility-aware effects require separate dated experiments. Do not mark them solved because a tool advertises support.

## Practice: a valid solid can still be a bad game asset

Use Mod Workshop's [Sculta prop fixture and receipt](https://github.com/Herbertofury/Mod-Workshop/blob/77e80da68f46797f37f3fd61fd91fde5a2bcf587/spec/SCULTA-ASSET-PILOT.md).
Start with the original editable recipe and export a GLB without the unwrap step.
Record which checks pass: dimensions, holes, material, manifold geometry.
Then inspect the imported mesh's actual UV layer; a successful import is not
proof it has usable texture coordinates. Add explicit unwrap, export twice, and
verify that geometry dimensions and triangle count stay fixed, a UV layer is
present, and the output is repeatable. Preserve the script and record the GLB
as a derivative, not a source replacement.

**Transfer check:** change one dimension and move both holes. Predict the
new dimensions and bore positions before exporting, then verify them in an
independent importer; verify target collision and actual gameplay as a separate
gate. Workshop tested the starting fixture on Linux with Sculta v0.4.6 and
Blender 4.3.2. The transfer exercise is a lesson, not a reported engine import,
production benchmark, or native mod export. Keep the GPL tool an external
authoring candidate until redistribution and integrations are reviewed.

# Working on Rgine

## Highest priority for the next Claude session

Before continuing branch work, rebase each unfinished branch onto the current
`main` and inspect its commit messages. Remove `Claude-Session` URL trailers
and Claude or Copilot co-author lines from rewritten commits, and keep them out
of new commits. The owner authorized a full history rewrite on 2026-12-24;
`origin/main` was updated then. Do not reintroduce the removed metadata. Any
later published-history rewrite still needs an exact lease and a check of
engine revision pins in separate game repositories.

Audit these artifacts before any commit or export:

| Artifact | Commit policy | Main risk |
| --- | --- | --- |
| `Claude-Session` URL trailer | Remove while rebasing local commits | Exposes a session ID and account-only metadata |
| Session transcripts | Never commit | May contain plaintext secrets and data read during the session |
| `.claude/settings.local.json` | Never commit | May record full approved commands, including inline credentials |
| `.claude/settings.json` | Commit only after inspection | Project environment rules may contain hardcoded tokens |

Check the staged paths, blobs and commit messages. Keep transcripts and local
settings out even if Git ignore rules are bypassed. Do not print transcript or
settings contents into reports while auditing them.

Read [the design](docs/design.md), [architecture](docs/architecture.md) and
[milestone checklist](docs/checklist.md) for the area you are changing.
The checklist distinguishes implemented behavior from targets. Keep decisions,
open questions and assumptions in [the interview](docs/interview.md).

## Keep the engine independent

- Rgine is a general-purpose engine. Keep gameplay rules, content, branding,
  project IDs and service configuration in the game. Never branch in engine
  code on a particular game, sample, level, title, asset name or repository.
- Keep personal projects and commercial game references out of every published
  file. This includes names, inspiration credits, paths, links, screenshots,
  prompts, reports, tests, fixtures, comments, examples, metadata, binaries,
  commit messages and release notes. Describe the technical requirement in
  generic terms. Keep required third-party license notices intact.
- Keep private comparison notes, scripts, fixtures and results under the
  ignored root `references/` directory. Keep actual ports in the respective
  game repositories. Never force-add private or generated files. Never archive
  the entire working directory for distribution.
- Engine tests, CI, samples and documentation must stand alone in a fresh
  checkout. Use original engine-owned demos and synthetic fixtures. Reproduce
  issues from external projects with minimal independent inputs. No test or
  build may depend on the presence of another game, local account or secret.
- Before committing, inspect the staged file list, diff, asset provenance and
  metadata. Run `python3 tools/check-tree.py --staged` followed by
  `git diff --cached --check`. Before Git initialization, omit `--staged`.
  Keep private search terms in ignored `references/private-terms.txt`, one per
  line. Use `python3 tools/check-tree.py --zip ARCHIVE` for engine sample ZIPs.
  The scanner supplements human review.

## Projects and agent workflow

- When the developer asks to delegate, use the [Codex roles](docs/test-plan.md#codex-agent-handoff).
  Coordinate from the current thread, hand off one scoped change to the
  programmer, and give its diff and verification evidence to a separate reviewer.
  Route port work to the assigned game checkout with its engine pin.
- Keep engine and game repositories separate. A shared sibling checkout works
  for games pinned to the same revision. Resolve the CLI for the requested
  project explicitly. Keep path and local MCP settings machine-local. Allow
  separate checkouts for different pins without changing another game's version.
- Commit the canonical engine repository and full Git commit ID in each
  game's `rgine.lock`. Never silently switch revisions or substitute a global
  install. Record explicit overrides and dirty state in development. Release
  builds require the exact clean pin. Ship only the selected runtime and modules.
- Do not clone an engine for each version or game. Reuse the checkout with that pin,
  or add a Git worktree. Check `rgine engines list` when you finish, and remove the
  worktrees that you created. See [installed engines](docs/architecture.md#installed-engines).
- Treat CLI and MCP as first-class interfaces. Follow [the MCP contract](docs/mcp.md).
  Expose discoverable schemas, examples, diagnostics and project instructions.
  Keep source edits scoped, revision-checked, transactional and recoverable.
  Inspect, plan, validate, apply, preview, replay and measure changes.
- Keep common scene properties, scripts and HTML/CSS-style HUDs editable in
  live preview without rebuilding the game. Preserve compatible state and the
  last working revision on failure. Explain when a restart or rebuild is needed.
  A future visual editor must share the same formats and validation. Keep
  agent services out of shipped gameplay and support offline local play.

## Runtime and content

- Use a modular Rust core, bounded scripts, fixed simulation ticks, seeded
  replay, stable IDs and explicit dependencies. Keep optional systems removable
  for lean builds. Support small 2D games through demanding 3D workloads.
  Measure CPU, GPU, memory and package costs before claiming improvements.
- Default to full drawing-buffer resolution. Retro rendering is opt-in per
  scene or camera with configurable base dimensions, aspect policy and integer scaling.
  Preserve keyboard, mouse, multi-touch, virtual sticks and buttons, responsive
  layout and safe areas. Keep genre samples small and the showcase full resolution.
- Add reusable UI controls and layout primitives to the engine when a game
  first needs them. Keep game styling and rules in the project. Use standalone
  engine tests for the shared behavior.
- Keep scenes, lighting, required assets and streamed dependencies explicit.
  Release unused CPU and GPU resources on scene changes and dynamic unload.
  Retain assets only through explicit ownership with observable memory budgets.
- Version original game assets, import settings and per-target texture, audio
  and quality profiles in the game. Cook optimized, reproducible outputs for
  each target. Put caches, staging, exports, captures, logs, profiles, temporary
  files and edit journals under the game's ignored `.rgine/` directory.
- Keep migration adapters versioned and test them against original synthetic
  fixtures. Support Unity, Godot and Unreal through documented source subsets
  and interchange formats. Preserve IDs and report approximations, unsupported
  assets and behavior requiring review. **Do not run Unity in batch mode.**
  Use text assets, existing exports or interactive editor workflows.
- Keep saves local, transactional, versioned and migration-tested. Use SQLite
  on native and IndexedDB on web. Isolate platform SDKs behind optional
  capability interfaces and test doubles. Keep credentials outside client builds.

## Platforms and distribution

- Target Windows, macOS, Linux, Android, iOS and web. Use portable wgpu/WGSL
  rendering with Vulkan where supported, Metal on Apple targets and WebAssembly
  with WebGPU and WebGL2 fallback in browsers. Verify each claimed target.
- Number the engine as `0.MINOR.PATCH+COMMIT` and follow the
  [version rules](docs/architecture.md#engine-versions). Raise the minor when a
  package of features is finished and the patch on each iteration within it. Run
  `tools/bump-version.py patch` or `minor` once per change, right before it enters
  `main`. The major stays 0 until the checklist is complete.
- Commit a build of the gallery only when the owner explicitly asks to update the
  one on GitHub Pages. Then run `tools/publish-gallery.py --publish`, which replaces
  `play/`. Keep every other build in ignored folders. See
  [the steps](docs/architecture.md#gallery-on-github-pages).
- For itch.io, produce a self-contained HTML5 ZIP with root `index.html`,
  relative URLs and required notices. Check the packaged build over HTTP,
  including input, audio activation and storage. Track hosted iframe validation
  separately. Never publish on the user's behalf without authorization.
- Keep Rgine MIT-licensed. Prefer permissive open-source dependencies allowing
  commercial use and modification without reciprocal source obligations.
  Check transitive licenses and retain notices. Isolate optional proprietary SDKs.
- Plan symbol stripping, compact scripts, obfuscation and optional cooked-data
  encryption by platform. Document key handling and client-side limits.
  Never promise that a distributed game cannot be inspected.

## Verification

- Follow the [test plan](docs/test-plan.md). Choose one case with
  `python3 tools/test-next.py --list`, reproduce its failure, then implement
  the behavior. Preserve the assertions and move the passing case into a
  required lane in `tools/acceptance/cases.txt`. Run the affected lane and
  the quick checks. Use `python3 tools/test-suite.py all` for a full local run.
- Leave changes unstaged and uncommitted until the developer requests a commit.
- Run `tools/check` for formatting, license checks, Clippy, native tests,
  standalone replays and CLI/MCP contracts. Use `tools/cargo` for the local
  Rust toolchain. Rebuild the CLI when embedded web files change.
- Run `tools/build-web` after player or renderer changes. Exercise relevant
  browser checks on both backends. Verify packaged files, visual changes,
  hot reload and failure recovery at the interface affected by the change.
- Keep behavioral regressions reproducible with engine-owned scenarios.
  Record build profile, revision, hardware, backend, resolution, sample count,
  warmup and timing coverage. Distinguish CPU submission from GPU execution.
  Report unavailable measurements and untested devices explicitly.
- Update affected documentation and checklist evidence together. Only mark
  a milestone complete after every acceptance gate has passed.

# Agent Instructions

This project uses **bd** (beads) for issue tracking. Run `bd prime` for full workflow context.

> **Architecture in one line:** Issues live in a local Dolt database
> (`.beads/dolt/`); cross-machine sync uses `bd dolt push/pull` (a
> git-compatible protocol), stored under `refs/dolt/data` on your git
> remote — separate from `refs/heads/*` where your code lives.
> `.beads/issues.jsonl` is a passive export, not the wire protocol.
>
> See [sync-concepts](https://github.com/gastownhall/beads/blob/main/docs/core-concepts/sync-concepts.md)
> for the one-screen overview and anti-patterns (don't treat JSONL as the
> source of truth; don't `bd import` during normal operation; don't
> reach for third-party Dolt hosting before trying the default).

## Quick Reference

```bash
bd ready              # Find available work
bd show <id>          # View issue details
bd update <id> --claim  # Claim work atomically
bd close <id>         # Complete work
bd dolt push          # Push beads data to remote
```

## Non-Interactive Shell Commands

**ALWAYS use non-interactive flags** with file operations to avoid hanging on confirmation prompts.

Shell commands like `cp`, `mv`, and `rm` may be aliased to include `-i` (interactive) mode on some systems, causing the agent to hang indefinitely waiting for y/n input.

**Use these forms instead:**
```bash
# Force overwrite without prompting
cp -f source dest           # NOT: cp source dest
mv -f source dest           # NOT: mv source dest
rm -f file                  # NOT: rm file

# For recursive operations
rm -rf directory            # NOT: rm -r directory
cp -rf source dest          # NOT: cp -r source dest
```

**Other commands that may prompt:**
- `scp` - use `-o BatchMode=yes` for non-interactive
- `ssh` - use `-o BatchMode=yes` to fail instead of prompting
- `apt-get` - use `-y` flag
- `brew` - use `HOMEBREW_NO_AUTO_UPDATE=1` env var

<!-- shared-working-agreements:start -->

## Working agreements (apply to every Kompakkt repo)

- **Keep the user in the loop.** Ask early and ask often; do not assume. If a task is ambiguous, or a decision has more than one reasonable answer, stop and ask instead of picking one.
- **Offer options when you ask.** Every question should list concrete alternatives with their trade-offs, never an open-ended prompt.
- **Never commit, push, or rewrite history.** No `git commit`, `git push`, `git checkout`, `git rebase`, and no `but commit`, `but amend`, `but land`, or `but push`. Never open a PR. The user owns the commit process. Read-only inspection (`git status`, `git diff`, `git log`, `but status`, `but diff`) is fine.
- **Never use git worktrees.** Not for any purpose. This setup uses GitButler, and worktrees interfere with it.
- **Never start, stop, restart, or build Docker/Compose services.** Do not run `docker`, `docker compose`, or scripts that wrap them. If a change needs a container restart or rebuild, say so and let the user run it.
- **Do not start long-running servers** (`bun start` / `ng serve`, `bun run dev`, watchers). Verify with builds, linters, formatters and type checks instead, and ask when a running service is genuinely required.
- **No long comments.** A single-line `//` (or `#`) comment is fine when it explains something non-obvious. Do not add multi-line explanation blocks, restate what the code does, or leave commented-out code. Doc comments on public APIs are still welcome.
- **Do not bump `@kompakkt/*` dependencies.** If a `@kompakkt` package needs a newer revision, report which package, which consuming repo, and why. The user updates the pin.

<!-- shared-working-agreements:end -->

## obj2gltf-rs-specific working agreements

- Track all work in the local beads project (`bd ready`, `bd create`, `bd close`). This repo has its **own** beads database (`.beads/`), separate from the deployment repo's; run `bd` commands from inside this directory.
- `.references/` is gitignored reference material (clones of wavefront-obj-io, obj2gltf, and the Khronos glTF repo with the glTF 2.0 and GLB specs). Read from it freely; never edit or commit anything inside it.

## Project Overview

This crate is a Rust implementation of OBJ → glTF 2.0 conversion, intended to fully replace the JavaScript `obj2gltf` package used by Kompakkt's Kompressor service (which is unmaintained and currently crashes with its pinned cesium override).

Final target: compile to WASM (`wasm32-unknown-unknown` via wasm-bindgen/wasm-pack) and load it inside Kompressor as a WASM worker (Bun supports worker_threads + WASM instantiation).

**Interface contract (do not break):** input (obj path/bytes + mtl + textures) → GLB buffer out → fed into `@gltf-transform` functions in Kompressor. All streaming, parsing, and GLB writing must happen inside the WASM/Rust side; TypeScript only hands over input and receives the finished GLB buffer, to avoid TS↔WASM call overhead.

## Repository Layout

- `src/` — the Rust crate.
- `examples/damaged-helmet/` — test model: `DamagedHelmet.obj` + `DamagedHelmet.mtl` + `texture_0..4.png`. For the GLB test, the mtl and all textures must end up **embedded** inside the GLB file.
- `.references/` — gitignored clones of wavefront-obj-io, obj2gltf, and the official Khronos glTF repo (glTF 2.0 spec + GLB container format spec).

## Candidate parsing crates (under evaluation)

- `wavefront-obj-io` (https://github.com/francisdb/wavefront-obj-io) — supports streaming .obj files (predictable memory usage).
- `obj-rs` (https://github.com/simnalamburt/obj-rs) — additionally supports .mtl files (claim must be verified by test; wavefront-obj-io does not support mtl).

## Build & Test

```bash
cargo build            # native build
cargo test             # unit tests
# WASM stage (later): wasm-pack build --target ... (to be decided)
# WASM-from-Bun test harness lives in this repo (see beads issue below); the real integration test inside Kompressor is a separate, later stage.
```

## Conventions & Patterns

- Runtime for driving tests from the TS side: Bun (matches the Kompakkt stack, which is locked to Bun 1.3.14).
- Beads issue `obj2gltf-rs-690` holds the current plan, crate evaluation notes, and decisions.

<!-- BEGIN BEADS INTEGRATION v:1 profile:minimal hash:46cd31e7 -->
## Beads Issue Tracker

This project uses **bd (beads)** for issue tracking. Run `bd prime` to see full workflow context and commands.

### Quick Reference

```bash
bd ready              # Find available work
bd show <id>          # View issue details
bd update <id> --claim  # Claim work
bd close <id>         # Complete work
```

### Rules

- Use `bd` for ALL task tracking — do NOT use TodoWrite, TaskCreate, or markdown TODO lists
- Run `bd prime` for detailed command reference and session close protocol
- Use `bd remember` for persistent knowledge — do NOT use MEMORY.md files

**Architecture in one line:** issues live in a local Dolt DB; sync uses `refs/dolt/data` on your git remote; `.beads/issues.jsonl` is a passive export. See https://github.com/gastownhall/beads/blob/main/docs/core-concepts/sync-concepts.md for details and anti-patterns.

## Agent Context Profiles

The managed Beads block is task-tracking guidance, not permission to override repository, user, or orchestrator instructions.

- **Conservative (default)**: Use `bd` for task tracking. Do not run git commits, git pushes, or Dolt remote sync unless explicitly asked. At handoff, report changed files, validation, and suggested next commands.
- **Minimal**: Keep tool instruction files as pointers to `bd prime`; use the same conservative git policy unless active instructions say otherwise.
- **Team-maintainer**: Only when the repository explicitly opts in, agents may close beads, run quality gates, commit, and push as part of session close. A current "do not commit" or "do not push" instruction still wins.

## Session Completion

This protocol applies when ending a Beads implementation workflow. It is subordinate to explicit user, repository, and orchestrator instructions.

1. **File issues for remaining work** - Create beads for anything that needs follow-up
2. **Run quality gates** (if code changed) - Tests, linters, builds
3. **Update issue status** - Close finished work, update in-progress items
4. **Handle git/sync by active profile**:
   ```bash
   # Conservative/minimal/default: report status and proposed commands; wait for approval.
   git status

   # Team-maintainer opt-in only, unless current instructions forbid it:
   git pull --rebase
   bd dolt push
   git push
   git status
   ```
5. **Hand off** - Summarize changes, validation, issue status, and any blocked sync/commit/push step

**Critical rules:**
- Explicit user or orchestrator instructions override this Beads block.
- Do not commit or push without clear authority from the active profile or the current user request.
- If a required sync or push is blocked, stop and report the exact command and error.
<!-- END BEADS INTEGRATION -->

<!-- BEGIN BEADS CODEX SETUP: generated by bd setup codex -->
## Beads Issue Tracker

Use Beads (`bd`) for durable task tracking in repositories that include it. Use the `beads` skill at `.agents/skills/beads/SKILL.md` (project install) or `~/.agents/skills/beads/SKILL.md` (global install) for Beads workflow guidance, then use the `bd` CLI for issue operations.

### Quick Reference

```bash
bd ready                # Find available work
bd show <id>            # View issue details
bd update <id> --claim  # Claim work
bd close <id>           # Complete work
bd prime                # Refresh Beads context
```

### Rules

- Use `bd` for all task tracking; do not create markdown TODO lists.
- Run `bd prime` when Beads context is missing or stale. Codex 0.129.0+ can load Beads context automatically through native hooks; use `/hooks` to inspect or toggle them.
- Keep persistent project memory in Beads via `bd remember`; do not create ad hoc memory files.

**Architecture in one line:** issues live in a local Dolt DB; sync uses `refs/dolt/data` on your git remote; `.beads/issues.jsonl` is a passive export. See https://github.com/gastownhall/beads/blob/main/docs/core-concepts/sync-concepts.md for details and anti-patterns.
<!-- END BEADS CODEX SETUP -->

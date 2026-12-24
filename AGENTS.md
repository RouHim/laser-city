# laser-city — Project Agent Instructions

User-level rules (~/.vibe/AGENTS.md) apply on top. Code, docs and tests are
English; conversation with the user is German; UI copy is German.

## UI work — impeccable workflow is mandatory

The UI style is pinned to the Apple Human Interface Guidelines (see
PRODUCT.md, Brand Commitments). The pinned brief wins over own taste.

1. Before any UI edit, read the impeccable playbooks in
   `.vibe/skills/impeccable/reference/`: `new-work.md` (or the reference for
   the matching command) and `craft-floor.md` (required before every UI edit).
2. Record or refresh the direction contract with the project-local launcher:
   `.vibe/skills/impeccable/scripts/impeccable surface-brief write <target> <body-file>`.
   Canonical briefs live in `.impeccable/surfaces/` and are committed.
3. Build code-led (Operate mode). Keep DOM, copy and function unless the
   brief explicitly changes them.
4. Capture renders with `... impeccable shot <url> --out .impeccable/review`
   and self-check against `craft-floor.md` (contrast, spacing, type, states).
   `.impeccable/review/` and `.impeccable/mocks/` are local runtime state
   (their own .gitignore) and are never committed.
5. Before finishing UI work: run `... impeccable detect --json --changed`
   once, fix mechanical findings, and update DESIGN.md when the visual
   system (tokens) changes.

The Vibe harness has no `impeccable-finish-reviewer`/`impeccable-documenter`
agent configs; do a pragmatic self-review against `craft-floor.md` instead
and disclose the substitution.

## Tool diagnosis rule

Never declare a tool or launcher broken after a single failed call. Trace
first: `sh -x <launcher> <verb>`, `<tool> --help`, probe/handshake commands.
Distinguish launcher errors (exit 127 with an explicit stderr message) from
engine/verb errors (e.g. a silent exit 2). Only fall back to manual
workarounds after a verified diagnosis, and label the fallback as such.

## Local run notes (hard-won, do not relearn the hard way)

- Start the server from a plain shell: `setsid nohup ./target/debug/laser-city-server`.
  The `tools.process.start` sandbox has no DNS resolution (upstream calls
  fail with "Temporary failure in name resolution").
- Never combine `pkill`/`grep` patterns with the server start in one shell
  command: the pattern matches the own command line and kills the own shell
  (SIGTERM, returncode -15). Use separate calls or `pkill -x`.
- rust-embed reads `crates/frontend/dist/` live in debug builds: after
  `trunk build` no server restart is needed.

#!/usr/bin/env python3
"""Validates the impeccable surface briefs in .impeccable/surfaces/.

Each brief must carry exactly one YAML frontmatter block (--- ... ---)
with a non-empty related_targets list. The surface-brief write tool has
previously prepended a duplicate block with an empty related_targets,
which frontmatter parsers read first, silently clobbering the real one.

Usage: scripts/check-surface-briefs.py [directory]
Default directory: .impeccable/surfaces (run from the repo root).
Exit 0 when all briefs are valid, 1 otherwise.
"""

import sys
from pathlib import Path


def check(path: Path) -> list[str]:
    errors = []
    lines = path.read_text(encoding="utf-8").splitlines()
    if not lines or lines[0].strip() != "---":
        return [f"{path}: missing opening frontmatter ---"]
    close = next(
        (i for i in range(1, len(lines)) if lines[i].strip() == "---"), None
    )
    if close is None:
        return [f"{path}: frontmatter block is not closed"]
    frontmatter = lines[1:close]
    related = [l for l in frontmatter if l.startswith("related_targets:")]
    if not related:
        errors.append(f"{path}: frontmatter has no related_targets")
    elif "[]" in related[0]:
        errors.append(f"{path}: related_targets is empty")
    rest = [l for l in lines[close + 1 :] if l.strip()]
    if rest and rest[0].strip() == "---":
        errors.append(f"{path}: duplicate frontmatter block after the first")
    return errors


def main() -> int:
    directory = (
        Path(sys.argv[1]) if len(sys.argv) > 1 else Path(".impeccable/surfaces")
    )
    briefs = sorted(directory.glob("*.md"))
    if not briefs:
        print(f"no surface briefs found in {directory}", file=sys.stderr)
        return 1
    failures = []
    for brief in briefs:
        failures.extend(check(brief))
    for failure in failures:
        print(failure, file=sys.stderr)
    if failures:
        return 1
    print(f"surface briefs ok ({len(briefs)} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

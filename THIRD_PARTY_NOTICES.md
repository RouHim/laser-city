# Third-Party Notices

This repository vendors or embeds the following third-party works:

- **impeccable skill** (`.vibe/skills/impeccable/`), by pbakaus and
  contributors, https://github.com/pbakaus/impeccable — Apache License 2.0
  (declared in the skill's `SKILL.md` frontmatter). Vendored unmodified as a
  project-local agent skill.
- **Inter font** (`crates/frontend/InterVariable.woff2`), by The Inter Project
  Authors, https://github.com/rsms/inter — SIL Open Font License 1.1, see
  `crates/frontend/OFL.txt`.
- **DejaVu Serif font** (`crates/shared/src/dejavu_serif_subset.ttf`, a
  Latin-1 subset of DejaVu Serif 2.37 created with fontTools
  `pyftsubset`), by the DejaVu project, https://dejavu-fonts.github.io/
  — Bitstream Vera Fonts Copyright (permissive license, see
  `crates/shared/src/dejavu_serif_LICENSE.txt`); DejaVu changes are in
  the public domain. Used for the city-name plaque outline text.
- **Stardos Stencil font** (`crates/shared/src/stardos_stencil_bold_subset.ttf`
  and `crates/shared/src/stardos_stencil_regular_subset.ttf`, Latin-1 subsets
  created with fontTools `pyftsubset`; family name records renamed to
  "LaserCity Stencil Serif" to comply with the Reserved Font Name clause),
  by Vernon Adams, https://github.com/google/fonts/tree/main/ofl/stardosstencil
  — SIL Open Font License 1.1, see `crates/shared/src/stardos_stencil_OFL.txt`.
  Selectable font for the city-name plaque outline text.
- **Allerta Stencil font** (`crates/shared/src/allerta_stencil_subset.ttf`,
  a Latin-1 subset created with fontTools `pyftsubset`; family name records
  renamed to "LaserCity Stencil Sans" to comply with the Reserved Font Name
  clause), by Matt McInerney, https://github.com/google/fonts/tree/main/ofl/allertastencil
  — SIL Open Font License 1.1, see `crates/shared/src/allerta_stencil_OFL.txt`.
  Selectable font for the city-name plaque outline text.

All other code in this repository is MIT licensed, see `LICENSE`.

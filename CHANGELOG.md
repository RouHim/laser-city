# [1.1.0](https://github.com/RouHim/laser-city/compare/v1.0.0...v1.1.0) (2026-12-29)


### Features

* **print:** add material and plaque controls ([#23](https://github.com/RouHim/laser-city/issues/23)) ([7e35473](https://github.com/RouHim/laser-city/commit/7e354730b7d2883a6754d5420dfd1b0619b160a0))

# [1.0.0](https://github.com/RouHim/laser-city/compare/v0.8.0...v1.0.0) (2026-12-28)


* feat(export)!: STL export for 3D printing with selectable output size ([#20](https://github.com/RouHim/laser-city/issues/20)) ([44e87fd](https://github.com/RouHim/laser-city/commit/44e87fddb819ee467364557699484d67f34c5699))


### BREAKING CHANGES

* the share-URL schema is now v=2 (span_width, width_mm, height_mm); the old span_height parameter is removed and v=1 URLs are rejected with a German error. Previously shared links stop working and must be re-shared.

* fix(export): address code-review findings for the STL export

- report an invalid output height as InvalidHeightMm instead of InvalidWidthMm (new shared variant plus German mappings in frontend and server)
- derive walls from the repaired cap boundary and gate the export on a final watertightness check: T-junctions made interior cap edges look like boundary, emitting spurious walls and non-manifold edges (four incident triangles) for plaque geometry
- validate the derived excerpt height for place-less URL configs and reject the removed span_height parameter instead of silently preserving it
- repair the impeccable surface briefs (duplicated frontmatter, restored deleted sections)

# [0.8.0](https://github.com/RouHim/laser-city/compare/v0.7.0...v0.8.0) (2026-12-27)


### Features

* **geometry:** allow width factor down to 0.25 ([#19](https://github.com/RouHim/laser-city/issues/19)) ([fc569ba](https://github.com/RouHim/laser-city/commit/fc569bae5c72b69ffad969a78203d0dd0b87a553))

# [0.7.0](https://github.com/RouHim/laser-city/compare/v0.6.1...v0.7.0) (2026-12-27)


### Features

* **plaque:** selectable plaque fonts with stencil default ([#18](https://github.com/RouHim/laser-city/issues/18)) ([731a29c](https://github.com/RouHim/laser-city/commit/731a29cba1991dcc830f1bc365f7a0ec3e224f1b))

## [0.6.1](https://github.com/RouHim/laser-city/compare/v0.6.0...v0.6.1) (2026-12-27)


### Bug Fixes

* check map excerpt size in ground meters instead of projected mercator meters ([#17](https://github.com/RouHim/laser-city/issues/17)) ([2b39797](https://github.com/RouHim/laser-city/commit/2b39797b6da9321c2bb45e36552528777d3e6747))

# [0.6.0](https://github.com/RouHim/laser-city/compare/v0.5.1...v0.6.0) (2026-12-27)


### Features

* share map configuration via URL ([#15](https://github.com/RouHim/laser-city/issues/15)) ([b23be70](https://github.com/RouHim/laser-city/commit/b23be70757b4dc4cf062ae4786ece71ee817f2fd))

## [0.5.1](https://github.com/RouHim/laser-city/compare/v0.5.0...v0.5.1) (2026-12-26)


### Performance Improvements

* debounce the 2D preview geometry build ([#14](https://github.com/RouHim/laser-city/issues/14)) ([aee3fa6](https://github.com/RouHim/laser-city/commit/aee3fa64c7c810f81e83e084c86e49f5b3829df9))

# [0.5.0](https://github.com/RouHim/laser-city/compare/v0.4.0...v0.5.0) (2026-12-26)


### Bug Fixes

* **export:** use official material cut parameters and explain xTool 3D preview ([#12](https://github.com/RouHim/laser-city/issues/12)) ([b84d911](https://github.com/RouHim/laser-city/commit/b84d911d3ca4fb956d6089606e8163e0e3e87cdc))


### Features

* full-width desktop layout with larger preview and cleaner UI ([#13](https://github.com/RouHim/laser-city/issues/13)) ([491dcf5](https://github.com/RouHim/laser-city/commit/491dcf5be66ff5d2f0e7ef30259dc8891c22fa7b))

# [0.4.0](https://github.com/RouHim/laser-city/compare/v0.3.1...v0.4.0) (2026-12-26)


### Features

* add interactive 3D laser layer preview ([#11](https://github.com/RouHim/laser-city/issues/11)) ([3fd6255](https://github.com/RouHim/laser-city/commit/3fd625590d704dce3cb11386b11397d64c33bd98))
* picture look with class-based road widths, negative water/parks and integrated name plaque ([#10](https://github.com/RouHim/laser-city/issues/10)) ([99f7189](https://github.com/RouHim/laser-city/commit/99f7189b90c304b8a48a4e1e08632c89f90f39ef))

## [0.3.1](https://github.com/RouHim/laser-city/compare/v0.3.0...v0.3.1) (2026-12-24)


### Bug Fixes

* address cutout review findings ([#6](https://github.com/RouHim/laser-city/issues/6)) ([830647d](https://github.com/RouHim/laser-city/commit/830647d274a53a4d61231e88d9e43b1dfbb03e84))

# [0.3.0](https://github.com/RouHim/laser-city/compare/v0.2.0...v0.3.0) (2026-12-24)


### Features

* **frontend:** refine wordmark and material select ([ae28f87](https://github.com/RouHim/laser-city/commit/ae28f8704882088b58df8429e7ea3c384a030583))

# [0.2.0](https://github.com/RouHim/laser-city/compare/v0.1.0...v0.2.0) (2026-12-24)


### Bug Fixes

* complete review residual fixes ([7f6ce6b](https://github.com/RouHim/laser-city/commit/7f6ce6b6c81e7587aed29de3b5102fbd749e9108))


### Features

* **frontend:** add favicon and logo ([49cd942](https://github.com/RouHim/laser-city/commit/49cd9428a5cbbf502db21e30e7b54e8d39055c18))


### Performance Improvements

* **server:** use mimalloc as global allocator ([d58dd5d](https://github.com/RouHim/laser-city/commit/d58dd5d19348e22f4359051d8cd503b841c82599))

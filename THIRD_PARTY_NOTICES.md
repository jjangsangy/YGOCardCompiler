# Third-Party Notices

YGOCardCompiler is licensed under the GNU Affero General Public License v3.0 (`AGPL-3.0-only`; see [`LICENSE`](./LICENSE)). The following third-party components are incorporated into or used to generate distributed artifacts of this project.

## 1. yugilife (`AGPL-3.0-only`)

- **Upstream:** <https://github.com/alixsep/yugilife>
- **Author:** Alixsep
- **License:** GNU Affero General Public License v3.0 (`AGPL-3.0-only`)
- **Files in this repository:**
  - `crates/ygo-psct-core/src/yugilife.rs` — 3D RGB polynomial color-grading engine, Series-10 `chromapair` preset coefficients, and bevel geometry ported from TypeScript/JSON to Rust (`2026-10-28`, modified through `2026-11-06`).
  - `crates/ygo-psct-core/src/yugilife_s10_data.rs` — embedded Series-10 WebP data URIs and outlined SVG glyph paths derived from `alixsep/yugilife` (`2026-10-28`, updated through `2026-11-06`).
  - `web/public/s10/*` — Series-10 card frame, orb, icon, star, bracket, and link arrow assets derived from `alixsep/yugilife` (`2026-11-01`).

## 2. Project Ignis (`AGPL-3.0`)

- **Upstream:**
  - <https://github.com/ProjectIgnis/CardScripts>
  - <https://github.com/ProjectIgnis/Distribution>
  - <https://github.com/ProjectIgnis/DeltaBagooska>
- **Copyright:** Copyright (C) 2020–2025 Project Ignis contributors
- **License:** GNU Affero General Public License v3.0 (`AGPL-3.0`)
- **Usage:**
  - Short Lua metadata excerpts from `CardScripts` (`c1784686.lua`, `c23020408.lua`) in `tests/oracle_corpus.rs`.
  - Archetype/string tables from `Distribution` (`strings.conf`) and `DeltaBagooska` (`strings-delta.conf`) ingested at build time to generate the deployed `cards-index.bin`.

## 3. Compiled WebAssembly & Frontend Runtime Dependencies

The compiled WebAssembly bundle (`ygo-psct-wasm`) statically links third-party Rust crates licensed under MIT (including dual-licensed `MIT OR Apache-2.0` crates, for which MIT is elected) and `Unicode-3.0`. The web loader also bundles `fzstd` (<https://github.com/101arrowz/fzstd>, Copyright (c) 2020 Arjun Barrett, MIT License) for client-side Zstandard decompression of the WASM binary and card index. Full copyright and permission notices are generated into [`web/public/THIRD_PARTY_LICENSES.txt`](./web/public/THIRD_PARTY_LICENSES.txt) via `bun run licenses:wasm` (in `web/`) and shipped alongside the web build.

## 4. Bundled Web Fonts (`SIL OFL 1.1`)

The Series-10 card renderer bundles the following fonts under the SIL Open Font License 1.1 (license texts are shipped in `web/public/fonts/OFL-*.txt` and in [`web/public/THIRD_PARTY_LICENSES.txt`](./web/public/THIRD_PARTY_LICENSES.txt)):

- **YGOCardTitle** (`web/public/fonts/ygocard-title-*.woff2`) — SIL OFL 1.1 derivative of Spectral SC SemiBold. Copyright 2017 The Spectral Project Authors (<https://github.com/productiontype/Spectral>). Card titles.
- **Spectral** (`web/public/fonts/spectral-*.woff2`) — Copyright 2017 The Spectral Project Authors (<https://github.com/productiontype/Spectral>). Lore body, flavor italic text, and footer labels.
- **Spectral SC** (`web/public/fonts/spectral-sc-*.woff2`) — Copyright 2017 The Spectral Project Authors (<https://github.com/productiontype/Spectral>). Type line, Pendulum scales, and ATK/DEF labels.
- **Noto Serif** (`web/public/fonts/noto-serif-greek-400-normal.woff2`) — Copyright 2022 The Noto Project Authors (<https://github.com/notofonts/latin-greek-cyrillic>). Greek fallback subset.

## 5. Trademark Disclaimer

YGOCardCompiler is an independent, fan-made tool and is not affiliated with, endorsed by, or sponsored by Konami Digital Entertainment. Yu-Gi-Oh! and all related card names, artwork, and trademarks are the property of Studio Dice / SHUEISHA, TV TOKYO, KONAMI.

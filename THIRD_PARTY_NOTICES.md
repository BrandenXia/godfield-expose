# Third-party materials

God Field is an independent game available at [godfield.net](https://godfield.net/). This extension is an unofficial project and is not affiliated with or endorsed by the game's creator.

The following materials originate from God Field and remain the property of their respective owners:

- Item names, translations, category labels, stat labels, and item metadata in `extension/catalog.js`, derived from the game's public `/i18n/<language>.json` catalogs.
- The original item sprites in `tests/assets/`, retained as offline browser-test fixtures. Their exact source URLs are listed in that directory's README.
- Original item artwork visible in the preview in `docs/images/`. The running extension loads artwork from the game's own public image URLs.

Public availability of these files does not imply a separate license or ownership grant. This repository does not claim ownership of the game's name, translations, item designs, or artwork.

Playwright is a development dependency distributed under the Apache License 2.0. Its dependency licenses are provided by the installed packages. It is not included in the extension ZIP.

The local move advisor incorporates the Rust `gfcore` engine, learned policies, and value models from [xu-shawn/godfield-bots](https://github.com/xu-shawn/godfield-bots), pinned to `3bc66629ab8c72e5ffa1edfd0e9faee1e67d0b25`. Provenance and build details are in `bot-engine/README.md`. Upstream source notices and the licenses for the Rust dependencies compiled into WebAssembly are included in `extension/BOT_ENGINE_NOTICES.txt`, the extension ZIP, and the generated userscript.

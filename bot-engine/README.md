# Local move advisor engine

This is a WebAssembly integration of [xu-shawn/godfield-bots](https://github.com/xu-shawn/godfield-bots), pinned to commit `8b82626167f408147a9797d0c43819b8bf36fd76` (the supplied sibling checkout). `vendor/gfcore/src`, `vendor/gfcore/data`, and the vendor manifest/notices are copied without changes. The upstream Python runner, accounts, networking, and command submission are not used.

`src/lib.rs` is the browser JSON adapter. It constructs the exact received position, retains the whole attack queue and all seats, recognizes turn/defense/purchase decisions, counts pending refills, and uses real Dream model IDs. It calls the upstream candidate enumerator, heuristic, search rollouts, and bundled duel/multiplayer value networks.

The search uses `oracle=2` (exact hands), `dr=0`, one thread, at most ten heuristic candidates, and 32 rollouts per candidate. The upstream team focus and policy-improvement margins are preserved. The engine samples future events, but never replaces known enemy/allied hands with guessed gifts. It reports every candidate's command, heuristic score, mean model value and successful simulation count. When the leading heuristic move cannot be simulated, the advisor explicitly labels its fallback. These are bounded-search recommendations, not proven optimal moves or calibrated win probabilities; upstream unsupported future mechanics may stop a rollout early.

The current actor is determined from the game state: attack-turn player on an ordinary turn, target on defense, source on a purchase offer. The panel identifies that player explicitly; it does not infer the user's identity from names or account IDs. Missing inventories, unknown real cards, oversized positions, invalid fields, Confusion, cached/pending writes, disconnected rooms, and stale updates clear or withhold advice.

## Build

Rust 1.93+ and the `wasm32-unknown-unknown` target are needed only when rebuilding the engine:

```sh
rustup target add wasm32-unknown-unknown
npm run build:bot
npm run build:userscript
```

The committed `extension/bot-engine.js` contains the binary and its SHA-256. Normal packaging and JavaScript tests use this payload without requiring Rust or the sibling checkout. `Cargo.lock` pins the compiled dependencies. The generated module has no host imports and runs in a dedicated browser worker, with no network calls or game command APIs. The manifest permits local WebAssembly compilation; the userscript bundles the same code and binary. No server or Python process is required.

## Verification and updates

```sh
node --test tests/advisor.test.cjs
node scripts/advisor-test.cjs --all
npm run test:browser:all
```

The unit tests execute the actual WebAssembly engine. They cover winning attacks, real Dream identities, sensitivity to opponents' hidden cards, lethal defense, buying, teams, dead seats, refills and unknown data. Browser fixtures exercise both distributions, worker startup, real search results, current-actor labels, full information, language changes, stale/cached updates, room cleanup, click passthrough, and narrow layouts. Fixtures do not join live rooms or test Tampermonkey's installation process.

To update upstream, deliberately replace the vendored source/models, record the new commit, review `position()` against the public client's room schema, rebuild, and rerun these checks. Keep the dependency and MT19937 notices in `extension/BOT_ENGINE_NOTICES.txt`; the packagers include them in both distributions.

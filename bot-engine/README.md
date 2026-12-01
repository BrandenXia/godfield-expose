# Local move advisor engine

This is a WebAssembly integration of [xu-shawn/godfield-bots](https://github.com/xu-shawn/godfield-bots), pinned to commit `8b82626167f408147a9797d0c43819b8bf36fd76` (the supplied sibling checkout). `vendor/gfcore/src`, `vendor/gfcore/data`, and the vendor manifest/notices are copied without changes. The upstream Python runner, accounts, networking, and command submission are not used.

`src/lib.rs` is the browser JSON adapter. It constructs the exact received position, retains the whole attack queue and all seats, recognizes turn/defense/purchase decisions, counts pending refills, and uses real Dream model IDs. It calls the upstream candidate enumerator, heuristic and search rollouts. The default uses the original duel/multiplayer networks; the optional retrained profile uses the new checkpoints and policy overrides in `models/`, loaded by `src/fullinfo.rs`.

The search uses `oracle=2` (exact hands), `dr=0`, one thread, and 32 final rollouts per candidate. The standard path retains the v0.8.3 shortlist. When the user enables experimental broader search, the advisor-specific `src/decision.rs` screens up to 128 heuristic-generated moves with four exact-hand rollouts each, preserves every original top-ten candidate, and adds up to six promising alternatives. The screening RNG is separate from the final scoring RNG. An added candidate must beat the original recommendation by more than 0.05 model value, independently of the upstream heuristic override margin. The option is off by default because the benchmarks do not establish a strength gain. This improves coverage of moves omitted by the hidden-information heuristic without replacing the simulator or retraining the value networks. The upstream team focus and policy-improvement margins are preserved. The engine samples future events, but never replaces known enemy/allied hands with guessed gifts. It reports every candidate's command, heuristic score, mean model value and successful simulation count. When the leading heuristic move cannot be simulated, the advisor explicitly labels its fallback. These are bounded-search recommendations, not proven optimal moves or calibrated win probabilities; upstream unsupported future mechanics may stop a rollout early.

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

## Offline benchmarking

`python3 scripts/benchmark-advisor.py --pairs 512 --seed 2026113000 --mode duel --output /tmp/advisor-duels.json` builds a native benchmark using the same catalog and decision code as the browser. It compares expanded selection against the v0.8.3 exact-hand search, with identical deals and swapped seats. Add `--guard` to test the shipped conservative threshold; without it, the benchmark tests the initial unguarded expansion. `--mode ffa` rotates the candidate through four seats; `--mode team` swaps the candidate team in 2v2. Both sides keep real Dream identities. Neither side makes network calls.

Reports include paired confidence intervals across deals, unsupported/illegal/capped games, native decision latency, and the unchanged value network's Brier score, log loss and calibration bins against completed-game outcomes. An entire deal group is excluded from the win-rate estimate if any rotation fails, and exclusions are reported. Calibration rows from the same game are correlated; their counts are not independent validation samples. Rollouts, shortlists and simulator support remain bounded, and simulator results do not establish live-match win rates.

See [the v0.8.4 benchmark report](../docs/advisor-search-benchmark.md) for the earlier search-only experiment. The [v0.9.0 training report](../docs/fullinfo-training.md) documents actual fine-tuning on full-information self-play and policy retuning. The new profile is optional; the original remains the default because stronger match play is not established.

`--profile FILE` compares a custom model and policy against the original advisor.
The JSON accepts an optional `model` path, `policy` weight overrides, and `margin`.
Omitting `model` tests policy alone; an empty policy tests the model alone. The
wrapper locks an output path, verifies catalog/binary/profile/model hashes, and
resumes per-deal checkpoint files. A changed configuration requires a new output
path. `fullinfo_data`, `model_probe`, and the Python training/tuning scripts are
offline research tools and are not shipped as running browser components.

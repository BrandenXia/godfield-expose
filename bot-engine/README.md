# Local move advisor engine

This is a WebAssembly integration of [xu-shawn/godfield-bots](https://github.com/xu-shawn/godfield-bots), pinned to commit `3bc66629ab8c72e5ffa1edfd0e9faee1e67d0b25` (the supplied sibling checkout). The source tree, manifest, notices and five data files referenced by the engine are copied unchanged. Unused experimental checkpoints are omitted. The upstream Python runner, accounts, networking, and command submission are not used.

`src/lib.rs` is the browser JSON adapter. It constructs the exact received position, retains the whole attack queue and all seats, recognizes turn/defense/purchase decisions, counts pending refills, and uses real Dream model IDs. It also passes the turn owner and whether a guardian has already acted (`attackByGuardian`), so resolving a guardian attack does not trigger end-of-turn effects twice.

The default follows upstream `pn=bundled`. A two-seat game uses `policy_duel_wide.json` and `value_duel.json`. Larger tables use `policy_multi_wide2.json` and `value.json` even when only two players survive. The upstream policy ranks up to 24 heuristic options from its public view. The adapter mirrors the ordering in `Search::act` to expose the top ten and their individual simulation scores. It preserves the policy's first choice, team focus and override margins. An unaffordable purchase is shown only as a decline because the simulator resolves both answers identically in this case.

Search uses `oracle=2` (exact hands), `dr=0`, one thread, and 32 final rollouts per candidate. This retains the plugin's browser budget. The upstream room deployment uses 128. The optional v0.9.0 retrained profile keeps its own networks and tuned heuristic ordering in `models/`. Both profiles use the updated simulator and complete hands for final scoring.

Broader search screens up to 128 heuristic moves with four independent exact-hand rollouts each, retains the selected profile's shortlist, and adds up to six alternatives. An added move must beat the standard recommendation by more than 0.05 model value. Future gifts and random effects are sampled. Unsupported future mechanics may stop a rollout early. The panel identifies fallback picks and distinguishes heuristic scores from learned shortlist membership.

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
cargo test --manifest-path bot-engine/Cargo.toml --lib --release --locked
node --test tests/advisor.test.cjs
node scripts/advisor-test.cjs --all
npm run test:browser:all
```

The Rust test compares the default recommendations against upstream search on identical duel, free-for-all and team positions. The Node tests execute the actual WebAssembly engine. They cover winning attacks, real Dream identities, sensitivity to opponents' hidden cards, lethal defense, buying, teams, dead seats, refills and unknown data. Browser fixtures exercise both distributions, worker startup, real search results, current-actor labels, full information, language changes, stale/cached updates, room cleanup, click passthrough, and narrow layouts. Fixtures do not join live rooms or test Tampermonkey's installation process.

To update upstream, deliberately replace the vendored source/models, record the new commit, review `position()` against the public client's room schema, rebuild, and rerun these checks. Keep the dependency and MT19937 notices in `extension/BOT_ENGINE_NOTICES.txt`; the packagers include them in both distributions.

## Offline benchmarking

`python3 scripts/benchmark-advisor.py --pairs 512 --seed 2026113000 --mode duel --output /tmp/advisor-duels.json` builds a native benchmark using the same catalog and decision code as the browser. It compares expanded selection against the current default exact-hand search, with identical deals and swapped seats. Add `--guard` to test the shipped conservative threshold; without it, the benchmark tests the initial unguarded expansion. `--mode ffa` rotates the candidate through four seats; `--mode team` swaps the candidate team in 2v2. Both sides keep real Dream identities. Neither side makes network calls.

Reports include paired confidence intervals across deals, unsupported/illegal/capped games, native decision latency, and each side’s Brier score, log loss and calibration bins against completed-game outcomes. An entire deal group is excluded from the win-rate estimate if any rotation fails, and exclusions are reported. Calibration rows from the same game are correlated; their counts are not independent validation samples. Rollouts, shortlists and simulator support remain bounded, and simulator results do not establish live-match win rates.

See [the v0.8.4 benchmark report](../docs/advisor-search-benchmark.md) for the earlier search-only experiment. The [v0.9.0 training report](../docs/fullinfo-training.md) documents actual fine-tuning on full-information self-play and policy retuning. For those historical results, use plugin commit `72ee351`. Its baseline predates the learned shortlist and the new upstream networks.

`--profile FILE` compares a custom model and policy against the current default advisor.
The JSON accepts an optional `model` path, `policy` weight overrides, and `margin`.
Custom profiles use heuristic ordering by default for compatibility with v0.9.0. Set `"bundledPolicy": true` to retain learned ranking when testing new value weights. The
wrapper locks an output path, verifies catalog/binary/profile/model hashes, and
resumes per-deal checkpoint files. A changed configuration requires a new output
path. `fullinfo_data`, `model_probe`, and the Python training/tuning scripts are
offline research tools and are not shipped as running browser components.

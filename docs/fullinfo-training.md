# Full-information retraining (v0.9.0)

This release actually fine-tunes both neural networks and retunes the move policy.
The original upstream source and checkpoints remain unchanged in `vendor/gfcore`.
The new checkpoints are `bot-engine/models/fullinfo-duel.json` and
`fullinfo-multi.json`. They are derivatives of the original card-aware models,
not networks trained from random initialization.

## Data and selection

All 3,072 self-play games use the exact browser catalog and real hands, including
Dream identities. No accounts, live rooms, or network game traffic are involved.
Search uses `oracle=2`, Dream disguising off, eight candidates and eight rollouts.
Five percent of decisions explore the top four heuristic options. Fifteen percent
of turn boundaries are sampled; each living player's final outcome is its label.
Wins are 1, losses 0, draws 0.5, with shared team outcomes. All games completed;
none were excluded for errors or the decision cap.

| Split | Duel games / rows | Free-for-all games / rows | Team games / rows |
| --- | ---: | ---: | ---: |
| Training | 1,024 / 10,576 | 512 / 18,617 | 512 / 15,370 |
| Validation | 256 / 2,596 | 128 / 4,359 | 128 / 3,936 |
| Test | 256 / 2,880 | 128 / 4,685 | 128 / 3,565 |

The split is by entire game, with disjoint deterministic seeds. Rows from one
game never cross splits. The trainer checks seed overlap, shard completion,
row counts, finite features, card IDs and labels. Data generation commits a
manifest after each 32-game shard, making interrupted runs resumable. Dataset
and initialization hashes are retained in the [training report](benchmarks/advisor-0.9.0-training.json).
Raw datasets stay in the ignored `.local/fullinfo` directory and can be regenerated.

The architecture and original feature normalization are preserved: own hand,
strongest enemy hand, strongest ally hand, and table/condition features; 32-wide
card embeddings; two hidden layers of 256 and 128 units. The duel model has 138
numeric features, multiplayer 140. All embeddings and dense weights are trainable.
Search simulates **every** received hand; the leaf network directly embeds only
the three described hands and uses aggregates for the rest of the table. This
retraining does not add an all-player attention architecture or solve unknown
future gifts and random effects.

AdamW uses batch size 512, weight decay 0.01, gradient clipping at 1, seed 7401,
and learning rates 0.00001, 0.00005 and 0.0002, each for 12 epochs. Validation
log loss selects the learning rate and epoch. Test outcomes are read for scoring
only after selection. Duel selected rate 0.00001 / epoch 12; multiplayer selected
rate 0.00001 / epoch 3. Training uses PyTorch 2.9.1 and NumPy 2.3.5 on CPU.

## Untouched outcome test set

| Model | Original log loss | Retrained log loss | Original Brier | Retrained Brier |
| --- | ---: | ---: | ---: | ---: |
| Duel | 0.562541 | 0.558563 | 0.189122 | 0.187367 |
| Multiplayer | 0.487960 | 0.484956 | 0.158748 | 0.157108 |

Lower is better. These are modest observed prediction improvements, not evidence
of a higher match win rate. Rows within a game are correlated. The multiplayer
numbers pool FFA and teams; they do not establish improvement in every format.
Rust inference agrees with PyTorch across 519 independent generated positions,
with maximum absolute probability difference 0.00000012.

## Policy tuning and match evaluation

`scripts/tune-fullinfo.py` tests six fixed configurations per format: original,
attack, balanced, conservative, resource preservation, and growth. It changes
the actual candidate ranking and rollout policy, with the trained model fixed.
Every configuration uses identical pilot deals and seat rotations. A candidate
plays against the original exact-hand advisor with 32 rollouts; it receives no
information or compute advantage. The maximum pilot score selects the profile;
the original configuration wins ties. Pilot results are exploratory, not strength
claims. A separate tournament seed block checks the frozen selections.

The selected duel/team policy uses `def_neutral=8`, `def_elem=3`, `atk_scale=0.65`
(original: 5, 2, 0.8). FFA selected `def_neutral=0`, `def_elem=0`. Other weights
are unchanged. Tuning uses 960 games total across six profiles and three formats.
See the [complete policy and match reports](benchmarks/advisor-0.9.0-policy.json).

| Frozen profile vs original | Games | Score | Paired 95% interval | Parity |
| --- | ---: | ---: | --- | ---: |
| Duel, trained model + tuned policy | 512 | 51.95% | 48.16–55.74% | 50% |
| Duel, trained model only | 256 | 49.02% | 44.34–53.71% | 50% |
| Duel, tuned policy only | 256 | 49.02% | 44.34–53.71% | 50% |
| Teams, trained model + tuned policy | 128 | 51.95% | 45.20–58.71% | 50% |
| FFA, trained model + tuned policy | 128 | 18.75% | 11.99–25.51% | 25% |

All 1,280 holdout matches completed without illegal/unsupported match errors or
decision caps. Duel/teams award half a win for a draw. FFA competition scoring
awards a quarter win for a four-way draw, including during policy selection;
the value network's outcome/calibration label remains 0.5 for draws, matching
upstream. Benchmark `score` retains that original half-draw statistic for
compatibility; `winShareScore` and `winShare95Interval` are the FFA comparison
used here. Confidence intervals use paired deal groups, not individual positions.
The duel model-only and policy-only ablations share the first 128 deal groups of
the combined test; their identical aggregate scores are coincidental.

**Release decision:** ship the actual trained networks and selected policies as
**Advisor model → Retrained (experimental)**. Keep **Original** as the default.
The modest prediction gains did not establish stronger match play. The FFA
profile performed worse in this holdout and gets an additional in-panel warning;
its interval barely includes parity. Do not interpret the pilot's winning score
as confirmation, or quietly retune again on the holdout. Model selection and
policy selection were frozen before their respective tests.

Native timing is measured under concurrent local load and is not a browser latency
promise. The simulator and its supported future mechanics remain a limitation.
Training covers 1v1, four-player FFA, and 2v2; performance with other table sizes
or human opponents is not established. The optional broader-search switch is a
separate experiment; these tournaments use the standard ten-candidate search.

## Reproduction

Use Python 3.13 with `torch==2.9.1 numpy==2.3.5`, plus the Rust toolchain described
in [the engine README](../bot-engine/README.md). Nothing here is needed to run the
installed extension/userscript.

Generate the nine datasets with `scripts/fullinfo-data.py --output DIR --games N
--seed SEED --mode MODE --threads 4`. The seed/count table is:

| Mode | Training seed / games | Validation seed / games | Test seed / games |
| --- | --- | --- | --- |
| duel | 71000000 / 1024 | 72000000 / 256 | 73000000 / 256 |
| ffa | 71100000 / 512 | 72100000 / 128 | 73100000 / 128 |
| team | 71200000 / 512 | 72200000 / 128 | 73200000 / 128 |

```sh
python scripts/train-fullinfo.py \
  --train .local/fullinfo/train-duel \
  --validation .local/fullinfo/val-duel --test .local/fullinfo/test-duel \
  --init bot-engine/vendor/gfcore/data/value_duel.json \
  --output .local/fullinfo/models/duel.json
python scripts/train-fullinfo.py \
  --train .local/fullinfo/train-ffa .local/fullinfo/train-team \
  --validation .local/fullinfo/val-ffa .local/fullinfo/val-team \
  --test .local/fullinfo/test-ffa .local/fullinfo/test-team \
  --init bot-engine/vendor/gfcore/data/value.json \
  --output .local/fullinfo/models/multi.json
python scripts/tune-fullinfo.py --root .local/fullinfo --mode duel
python scripts/tune-fullinfo.py --root .local/fullinfo --mode ffa
python scripts/tune-fullinfo.py --root .local/fullinfo --mode team
```

Policy pilots use seeds 74000000 / 74100000 / 74200000 for duel / FFA / team,
with 32 / 16 / 16 deal groups respectively. Tournament seeds begin at 76000000 /
76100000 / 76200000. The benchmark accepts `--profile FILE` containing a model
path and policy parameter overrides; omitting `model` tests policy alone.
Per-deal checkpoint files and identity manifests reject changed inputs during
resume. Use a fresh output path after code, checkpoint, or profile changes.

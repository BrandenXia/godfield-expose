# Revealed-hand search evaluation — November 29, 2026

The advisor's value network already consumes opponent-card features. The hidden-information assumption lives primarily in upstream hand sampling and heuristic candidate ranking. The integration already disables hand sampling with `oracle=2`; this experiment changes candidate selection while retaining the original neural-network weights.

## Implemented search

Standard mode reproduces v0.8.3. The optional **Explore more moves (experimental, slower)** mode:

1. Screens up to 128 heuristic-generated commands using four simulations with the actual received hands.
2. Retains every candidate from the original shortlist and adds up to six promising alternatives.
3. Re-evaluates all finalists with 32 simulations using independent RNG seeds.
4. Keeps the standard recommendation unless an added move improves its estimated model value by more than 0.05.

The initial experiment omitted step 4. Its duel result did not establish an improvement, so broad search was not promoted to the default. The extra margin addresses optimistic selection among additional candidates; it is a safeguard, not a guarantee of better play. Both modes still use real hands and Dream identities. Neither mode clicks or submits moves.

## Method

The benchmark uses the same Rust decision code and catalog as the browser. Both competitors see exact hands; the baseline is the integrated v0.8.3 advisor, not the upstream hidden-information bot. Identical opening deals are replayed with candidate seats swapped in duels, all four candidate seats in free-for-all, and candidate teams swapped in 2v2. Scores count wins as 1 and draws as 0.5. The approximate 95% intervals treat each deal's rotation-average as one observation, accounting for the paired design.

Apocalypse begins at GF 150. Matches stop after 3,000 decisions. Failed or capped games are reported separately; a whole deal group is excluded if any rotation fails. Dream disguises are deliberately disabled for both competitors. Future game randomness is simulated, and differing moves can consume randomness differently. These are simulator comparisons, not live-match win-rate claims.

The 64-game pilot uses seed 2026112900 and informed the decision to run a larger test. The broad duel holdout uses 512 deals starting at 2026113000. The subsequent 0.05 guard was chosen after inspecting that result; its evaluation uses fresh seeds starting at 2026121000. Pilot, broad and guarded results must not be pooled as one independent confirmation.

## Results

| Search | Mode | Completed games | Score | Paired 95% interval | Parity |
| --- | --- | ---: | ---: | --- | ---: |
| Broad expansion | duel | 1024 | 48.5% | 46.1–50.9% | 50% |
| Broad expansion | ffa | 192 | 28.9% | 23.3–34.5% | 25% |
| Guarded expansion | duel | 512 | 49.9% | 47.2–52.6% | 50% |
| Guarded expansion | team | 128 | 53.5% | 47.0–60.1% | 50% |

All 1,856 holdout games completed without illegal moves, unsupported-mechanic failures or decision caps. The separate 64-game pilot also completed successfully. Every interval includes parity: none of these tests establishes a strength gain. The optional guarded mode therefore remains **off by default**. This is not proof that both algorithms are equally strong.

In the guarded duel run, the original and expanded sides had Brier scores of 0.1890 and 0.1912, and ten-bin calibration errors of 2.24 and 3.67 percentage points respectively (4,725 recorded positions per side). The expanded side's average prediction was 51.21%, versus a position-weighted outcome of 47.78%. This supports caution about optimistic evaluations; it does not isolate a retraining remedy. Position-weighted outcomes differ from game win rates, and confidence intervals for these correlated calibration samples were not estimated.

Cost also increased. In that run, observed native decision means were 22.1 ms for standard search and 36.4 ms for guarded expansion, with 95th percentiles of 59.2 and 108.4 ms. These are native measurements across different visited positions while other benchmarks were running, not browser latency guarantees. Separate WebAssembly stress cases took approximately 0.15–1.13 s for four players and 1.01–5.99 s for nine players (9–18 cards per hand). The broader mode runs in the existing worker and retains its timeout.

The [machine-readable results](benchmarks/advisor-0.8.4.json) include seeds, errors, timings, calibration bins and unchanged model fingerprints.

## Neural-network interpretation

The network's own-hand, strongest-enemy and strongest-ally features include their actual cards in the evaluated simulated position. In duels this includes both hands. Multiplayer detail is compressed: the other players contribute aggregate features and game simulation, rather than separate card-token lists for every seat. The candidate enumerator, rollout policy and supported simulator mechanics remain bounded.

The benchmark also records predictions at turn boundaries and compares them with completed-game outcomes, reporting Brier score, log loss and ten-bin calibration error. Positions from one game are correlated. These checks diagnose gross value errors but do not prove calibration against humans or optimal full-information play.

No network was retrained. The architecture already accepts opponent cards, and these experiments do not isolate a missing-card input defect or demonstrate that replacement weights would help. A defensible retraining experiment would use a separate generated training set, a frozen full-information policy, and new held-out games comparing the replacement network with the current one. The shipped weights and vendored engine source remain unchanged.

## Reproduce

```sh
python3 scripts/benchmark-advisor.py --pairs 512 --seed 2026113000 --mode duel --output /tmp/broad-duel.json
python3 scripts/benchmark-advisor.py --pairs 48 --seed 2026125000 --mode ffa --threads 2 --output /tmp/broad-ffa.json
python3 scripts/benchmark-advisor.py --pairs 256 --seed 2026121000 --guard --output /tmp/guarded-duel.json
python3 scripts/benchmark-advisor.py --pairs 64 --seed 2026126000 --mode team --guard --threads 2 --output /tmp/guarded-team.json
```

Regression tests execute the actual WebAssembly payload, preserve all original candidates, and verify that marginal extra moves do not displace the baseline. Browser tests verify the opt-in control, saved preference, candidate explanations, stale-result clearing, and native highlights in both distributions.

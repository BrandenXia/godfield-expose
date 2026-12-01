"""Compare a fixed policy grid on paired deals, then freeze per-mode winners.

Run after train-fullinfo.py has completed both models. Does not read tournament
holdouts. Each benchmark has resumable per-deal checkpoints.
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--root', type=Path, required=True)
p.add_argument('--mode', choices=['duel', 'ffa', 'team'], required=True)
p.add_argument('--threads', type=int, default=4)
p.add_argument('--summarize-only', action='store_true', help='Select from completed reports without rebuilding or rerunning games')
a = p.parse_args()
names = ['standard', 'attack', 'balanced', 'conserve', 'resources', 'growth']
weights = {
    'standard': {},
    'attack': {'def_neutral': 0, 'def_elem': 0},
    'balanced': {'def_neutral': 2, 'def_elem': 1, 'atk_scale': 1.0},
    'conserve': {'def_neutral': 8, 'def_elem': 3, 'atk_scale': .65},
    'resources': {'card_stat': .18, 'card_base': .45, 'mana_cost': .45,
                  'reserve_low': 1., 'reserve_high': .3},
    'growth': {'pray': 4, 'growth': 2.5},
}
(a.root/'profiles').mkdir(parents=True, exist_ok=True)
model = a.root/'models'/('duel.json' if a.mode == 'duel' else 'multi.json')
for name in names:
    (a.root/f'profiles/{a.mode}-{name}.json').write_text(json.dumps({'model': str(model.resolve()), 'policy': weights[name]}))
reports = {}
seed = {'duel': 74000000, 'ffa': 74100000, 'team': 74200000}[a.mode]
for name in names:
    output = a.root/f'tune-{a.mode}-{name}.json'
    profile = a.root/f'profiles/{a.mode}-{name}.json'
    if not a.summarize_only:
        with output.with_suffix('.log').open('a') as log:
            subprocess.run([sys.executable, 'scripts/benchmark-advisor.py', '--pairs', '32' if a.mode == 'duel' else '16',
                            '--seed', str(seed), '--mode', a.mode, '--threads', str(a.threads),
                            '--profile', str(profile), '--output', str(output)], stdout=log, stderr=log, check=True)
    reports[name] = json.loads(output.read_text())
    identity = json.loads(Path(str(output)+'.run.json').read_text())
    assert identity['modelSha256'] == hashlib.sha256(model.read_bytes()).hexdigest()
    assert reports[name]['profile'] == json.loads(profile.read_text())
    assert reports[name]['seed'] == seed and reports[name]['mode'] == a.mode
    assert reports[name]['completeGroups'] == (32 if a.mode == 'duel' else 16)
    assert not reports[name]['errors'], reports[name]['errors']
    # A four-way draw receives 1/4 of a win for competition scoring. The
    # evaluator's training/calibration label stays 1/2, matching upstream.
    groups = []
    for path in sorted(Path(str(output)+'.parts').glob('*.json')):
        matches = json.loads(path.read_text())
        assert all(m['score'] is not None for m in matches)
        groups.append(sum(.25 if a.mode == 'ffa' and m['score'] == .5 else m['score'] for m in matches)/len(matches))
    assert len(groups) == reports[name]['completeGroups']
    mean = sum(groups)/len(groups)
    se = math.sqrt(sum((x-mean)**2 for x in groups)/(len(groups)*(len(groups)-1)))
    reports[name]['winShareScore'] = mean
    reports[name]['winShare95Interval'] = [mean-1.96*se, mean+1.96*se]
    print(a.mode, name, mean, flush=True)
# Prefer the original parameters on a tie; pilots are noisy and not proof.
selected = max(names, key=lambda n: reports[n]['winShareScore'])
summary = {'mode': a.mode, 'selection': 'maximum paired pilot win share; fixed order breaks ties',
           'selected': selected, 'results': reports}
(a.root/f'tuning-{a.mode}.json').write_text(json.dumps(summary, indent=2)+'\n')
(a.root/f'profiles/{a.mode}-selected.json').write_text((a.root/f'profiles/{a.mode}-{selected}.json').read_text())
print(a.mode, 'selected', selected, flush=True)

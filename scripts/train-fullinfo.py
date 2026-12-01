"""Fine-tune card-aware value networks on disjoint full-information games.

Requires torch==2.9.1 and numpy==2.3.5. Selects learning rate and epoch on
validation only. Test outcomes are evaluated once, after selection.
"""
import argparse
import copy
import hashlib
import json
from pathlib import Path

import numpy as np
import torch


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def dataset(dirs, features):
    rows, tokens, games, manifests = [], [], set(), []
    for directory in dirs:
        run = json.loads((directory / 'run.json').read_text())
        count = 0
        for path in sorted(directory.glob('*.json')):
            if path.name in ('run.json', 'catalog.json'):
                continue
            m = json.loads(path.read_text())
            assert m['schema'] == 1 and m['oracle'] == 2 and m['features'] == 140
            assert not m['errors'] and m['completed'] == m['games'], m
            raw = np.fromfile(path.with_suffix('.bin'), dtype='<f4').reshape(-1, 141)
            tok = np.fromfile(path.with_suffix('.cards'), dtype='<u2').reshape(-1, 60)
            ids = np.fromfile(path.with_suffix('.games'), dtype='<u8')
            assert len(raw) == len(tok) == len(ids) == m['rows']
            assert np.isfinite(raw).all() and (tok < 1024).all()
            assert ((raw[:, 0] >= 0) & (raw[:, 0] <= 1)).all()
            assert ((ids >= m['seed']) & (ids < m['seed'] + m['games'])).all()
            seeds = set(range(m['seed'], m['seed'] + m['games']))
            assert not games & seeds, 'Duplicate game seeds'
            games.update(seeds)
            count += m['games']
            rows.append(raw)
            tokens.append(tok)
            manifests.append({'file': f'{directory.name}/{path.name}', 'manifest': m,
                              'sha256': {ext: sha(path.with_suffix(ext)) for ext in ('.json', '.bin', '.cards', '.games')},
                              'run': run})
        assert count == run['games'], f'Incomplete dataset: {directory}: {count}/{run["games"]}'
    raw = np.concatenate(rows)
    return (torch.from_numpy(raw[:, 1:1 + features].copy()),
            torch.from_numpy(np.concatenate(tokens).astype(np.int64)),
            torch.from_numpy(raw[:, 0].copy()), games, manifests)


class Net(torch.nn.Module):
    def __init__(self, source):
        super().__init__()
        self.source = source
        self.register_buffer('mean', torch.tensor(source['mean']))
        scale = torch.tensor(source['scale'])
        self.register_buffer('scale', torch.where(scale > 100, 0., scale))
        self.emb = torch.nn.Embedding(1024, source['dim'], padding_idx=0)
        self.layers = torch.nn.ModuleList([torch.nn.Linear(l['cols'], l['rows']) for l in source['layers']])
        with torch.no_grad():
            self.emb.weight.copy_(torch.tensor(source['emb']).reshape_as(self.emb.weight))
            self.emb.weight[0].zero_()  # Rust skips empty tokens, regardless of row 0.
            for layer, saved in zip(self.layers, source['layers']):
                layer.weight.copy_(torch.tensor(saved['w']).reshape_as(layer.weight))
                layer.bias.copy_(torch.tensor(saved['b']))

    def forward(self, x, t):
        e = self.emb(t.reshape(-1, 3, 20)).sum(2).flatten(1)
        z = torch.cat(((x - self.mean) * self.scale, e), dim=1)
        for i, layer in enumerate(self.layers):
            z = layer(z)
            if i + 1 < len(self.layers):
                z = z.tanh()
        return z.squeeze(1)

    def export(self):
        out = copy.deepcopy(self.source)
        out['emb'] = self.emb.weight.detach().flatten().tolist()
        for layer, saved in zip(self.layers, out['layers']):
            saved['w'] = layer.weight.detach().flatten().tolist()
            saved['b'] = layer.bias.detach().tolist()
        return out


@torch.no_grad()
def metrics(net, data):
    x, t, y = data[:3]
    logits = torch.cat([net(x[i:i+1024], t[i:i+1024]) for i in range(0, len(y), 1024)])
    p = logits.sigmoid()
    bins = (p * 10).long().clamp(max=9)
    return {'rows': len(y), 'games': len(data[3]),
            'logLoss': torch.nn.functional.binary_cross_entropy_with_logits(logits, y).item(),
            'brier': ((p-y)**2).mean().item(),
            'ece': sum(abs((p[bins == b]-y[bins == b]).sum().item()) for b in range(10))/len(y)}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for split in ('train', 'validation', 'test'):
        p.add_argument('--'+split, nargs='+', type=Path, required=True)
    p.add_argument('--init', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--epochs', type=int, default=12)
    p.add_argument('--rates', type=float, nargs='+', default=[1e-5, 5e-5, 2e-4])
    p.add_argument('--seed', type=int, default=7401)
    p.add_argument('--threads', type=int, default=2)
    a = p.parse_args()
    assert a.epochs > 0 and a.rates and min(a.rates) > 0
    torch.set_num_threads(a.threads)
    torch.use_deterministic_algorithms(True)
    source = json.loads(a.init.read_text())
    data = {s: dataset(getattr(a, s), len(source['mean'])) for s in ('train', 'validation', 'test')}
    for s, other in (('train', 'validation'), ('train', 'test'), ('validation', 'test')):
        assert not data[s][3] & data[other][3], f'Game leakage: {s}/{other}'
    baseline = Net(source)
    report = {'schema': 1, 'seed': a.seed, 'torch': torch.__version__, 'numpy': np.__version__,
              'initialSha256': sha(a.init), 'normalization': 'frozen from initial checkpoint',
              'training': {'epochs': a.epochs, 'rates': a.rates, 'batch': 512, 'weightDecay': .01},
              'datasets': {s: d[4] for s, d in data.items()}, 'trials': [],
              'baselineValidation': metrics(baseline, data['validation'])}
    a.output.parent.mkdir(parents=True, exist_ok=True)
    x, t, y = data['train'][:3]
    best = float('inf')
    for rate in a.rates:
        torch.manual_seed(a.seed)
        net = Net(source)
        opt = torch.optim.AdamW(net.parameters(), lr=rate, weight_decay=.01)
        rng = torch.Generator().manual_seed(a.seed)
        for epoch in range(1, a.epochs+1):
            net.train()
            for batch in torch.randperm(len(y), generator=rng).split(512):
                opt.zero_grad()
                loss = torch.nn.functional.binary_cross_entropy_with_logits(net(x[batch], t[batch]), y[batch])
                loss.backward()
                torch.nn.utils.clip_grad_norm_(net.parameters(), 1.)
                opt.step()
            net.eval()
            val = metrics(net, data['validation'])
            trial = {'rate': rate, 'epoch': epoch, 'validation': val}
            report['trials'].append(trial)
            if val['logLoss'] < best:
                best = val['logLoss']
                report['selected'] = trial
                a.output.write_text(json.dumps(net.export(), separators=(',', ':'))+'\n')
            print(json.dumps(trial), flush=True)
            a.output.with_suffix('.training.json').write_text(json.dumps(report, indent=2)+'\n')
    chosen = Net(json.loads(a.output.read_text()))
    report['trainedSha256'] = sha(a.output)
    assert report['trainedSha256'] != report['initialSha256']
    report['baselineTest'] = metrics(baseline, data['test'])
    report['trainedTest'] = metrics(chosen, data['test'])
    # Independent Rust inference can verify the exported weights on these rows.
    with torch.no_grad():
        vx, vt = data['test'][:2]
        parity = {'features': vx[:32].tolist(), 'cards': vt[:32].reshape(-1, 3, 20).tolist(),
                  'predictions': chosen(vx[:32], vt[:32]).sigmoid().tolist()}
    a.output.with_suffix('.parity.json').write_text(json.dumps(parity)+'\n')
    a.output.with_suffix('.training.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps({k: report[k] for k in ('selected', 'baselineTest', 'trainedTest')}), flush=True)


if __name__ == '__main__':
    main()

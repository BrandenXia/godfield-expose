"""Check that actual Rust game inference agrees with the trained PyTorch net."""
import argparse
import importlib.util
import json
from pathlib import Path
import subprocess

import torch

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--model', type=Path, required=True)
p.add_argument('--catalog', type=Path, required=True)
p.add_argument('--mode', choices=['duel', 'ffa', 'team'], required=True)
a = p.parse_args()
spec = importlib.util.spec_from_file_location('trainer', Path(__file__).with_name('train-fullinfo.py'))
trainer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(trainer)
source = json.loads(a.model.read_text())
rows = json.loads(subprocess.check_output(['bot-engine/target/release/model_probe', str(a.catalog), str(a.model), a.mode]))
x = torch.tensor([r['features'][:len(source['mean'])] for r in rows])
t = torch.tensor([r['cards'] for r in rows]).flatten(1)
with torch.no_grad():
    error = (trainer.Net(source)(x,t).sigmoid()-torch.tensor([r['prediction'] for r in rows])).abs().max().item()
assert error < 2e-6, error
print(json.dumps({'mode': a.mode, 'positions': len(rows), 'maxAbsoluteError': error}))

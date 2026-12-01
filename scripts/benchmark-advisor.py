"""Reproducible offline comparison with v0.8.3. No accounts or live games."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--pairs', type=int, default=32)
p.add_argument('--seed', type=int, default=2026112900)
p.add_argument('--mode', choices=['duel', 'ffa', 'team'], default='duel')
p.add_argument('--threads', type=int, default=4)
p.add_argument('--guard', action='store_true', help='Require added candidates to beat the old recommendation by 0.05')
p.add_argument('--profile', type=Path, help='Candidate model/policy configuration; baseline remains the shipped advisor')
p.add_argument('--output', type=Path, required=True)
args = p.parse_args()
if args.pairs < 1 or args.threads < 1:
    p.error('pairs and threads must be positive')
if args.guard and args.profile:
    p.error('profile and guard are separate comparisons')
args.output.parent.mkdir(parents=True, exist_ok=True)
# Concurrent pilot runners may meet at the same output. Only one may generate
# its shards; the next safely resumes the committed result.
lock = Path(str(args.output)+'.lock').open('w')
fcntl.flock(lock, fcntl.LOCK_EX)
env = dict(os.environ)
cargo = shutil.which('cargo') or subprocess.check_output(['rustup', 'which', 'cargo'], text=True).strip()
if not shutil.which('rustc'):
    env['RUSTC'] = subprocess.check_output(['rustup', 'which', 'rustc'], text=True).strip()
subprocess.run([cargo, 'build', '--offline', '--locked', '--release', '--manifest-path', str(ROOT / 'bot-engine/Cargo.toml'), '--bin', 'benchmark'], env=env, check=True)
# Use exactly the catalog embedded in the browser, including guardian/devil data.
catalog = subprocess.check_output(['node', '-e', "const fs=require('fs'),vm=require('vm');const c=vm.createContext({});vm.runInContext(fs.readFileSync('extension/catalog.js','utf8')+';globalThis.models=GODFIELD_CATALOG.models',c);process.stdout.write(JSON.stringify(c.models));"], cwd=ROOT)
args.output.parent.mkdir(parents=True, exist_ok=True)
identity = {'seed': args.seed, 'pairs': args.pairs, 'mode': args.mode, 'guard': args.guard,
            'catalog': hashlib.sha256(catalog).hexdigest(),
            'binary': hashlib.sha256((ROOT/'bot-engine/target/release/benchmark').read_bytes()).hexdigest()}
if args.profile:
    identity['profile'] = json.loads(args.profile.read_text())
    model = identity['profile'].get('model')
    if model:
        identity['modelSha256'] = hashlib.sha256(Path(model).read_bytes()).hexdigest()
manifest = Path(str(args.output)+'.run.json')
if manifest.exists() and json.loads(manifest.read_text()) != identity:
    raise SystemExit('Benchmark identity changed; choose a new output to keep checkpoints separate.')
manifest.write_text(json.dumps(identity, indent=2)+'\n')
with tempfile.TemporaryDirectory(prefix='godfield-benchmark-') as tmp:
    path = Path(tmp) / 'catalog.json'
    path.write_bytes(catalog)
    command=[str(ROOT / 'bot-engine/target/release/benchmark'), str(path), str(args.pairs), str(args.seed), args.mode, str(args.threads), str(args.output.resolve()), 'guard' if args.guard else 'broad']
    if args.profile:
        command.append(str(args.profile.resolve()))
    subprocess.run(command, check=True)

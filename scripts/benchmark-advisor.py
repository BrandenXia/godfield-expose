"""Reproducible offline comparison with v0.8.3. No accounts or live games."""
import argparse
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
p.add_argument('--output', type=Path, required=True)
args = p.parse_args()
if args.pairs < 1 or args.threads < 1:
    p.error('pairs and threads must be positive')
env = dict(os.environ)
cargo = shutil.which('cargo') or subprocess.check_output(['rustup', 'which', 'cargo'], text=True).strip()
if not shutil.which('rustc'):
    env['RUSTC'] = subprocess.check_output(['rustup', 'which', 'rustc'], text=True).strip()
subprocess.run([cargo, 'build', '--offline', '--locked', '--release', '--manifest-path', str(ROOT / 'bot-engine/Cargo.toml'), '--bin', 'benchmark'], env=env, check=True)
# Use exactly the catalog embedded in the browser, including guardian/devil data.
catalog = subprocess.check_output(['node', '-e', "const fs=require('fs'),vm=require('vm');const c=vm.createContext({});vm.runInContext(fs.readFileSync('extension/catalog.js','utf8')+';globalThis.models=GODFIELD_CATALOG.models',c);process.stdout.write(JSON.stringify(c.models));"], cwd=ROOT)
args.output.parent.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory(prefix='godfield-benchmark-') as tmp:
    path = Path(tmp) / 'catalog.json'
    path.write_bytes(catalog)
    subprocess.run([str(ROOT / 'bot-engine/target/release/benchmark'), str(path), str(args.pairs), str(args.seed), args.mode, str(args.threads), str(args.output.resolve()), 'guard' if args.guard else 'broad'], check=True)

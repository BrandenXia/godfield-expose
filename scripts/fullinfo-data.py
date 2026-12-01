"""Generate checkpointed full-information search games; no live accounts or rooms."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--output', type=Path, required=True)
p.add_argument('--games', type=int, required=True)
p.add_argument('--seed', type=int, required=True)
p.add_argument('--mode', choices=['duel', 'ffa', 'team'], required=True)
p.add_argument('--threads', type=int, default=4)
a = p.parse_args()
if min(a.games, a.threads) < 1:
    p.error('games and threads must be positive')
env = dict(os.environ)
cargo = shutil.which('cargo') or subprocess.check_output(['rustup', 'which', 'cargo'], text=True).strip()
if not shutil.which('rustc'):
    env['RUSTC'] = subprocess.check_output(['rustup', 'which', 'rustc'], text=True).strip()
subprocess.run([cargo, 'build', '--offline', '--locked', '--release', '--manifest-path', str(ROOT/'bot-engine/Cargo.toml'), '--bin', 'fullinfo_data'], env=env, check=True)
a.output.mkdir(parents=True, exist_ok=True)
catalog = subprocess.check_output(['node', '-e', "const fs=require('fs'),vm=require('vm'),c=vm.createContext({});vm.runInContext(fs.readFileSync('extension/catalog.js','utf8')+';globalThis.models=GODFIELD_CATALOG.models',c);process.stdout.write(JSON.stringify(c.models));"], cwd=ROOT)
source = hashlib.sha256()
for path in sorted((ROOT/'bot-engine/src').rglob('*.rs')) + sorted((ROOT/'bot-engine/vendor').rglob('*')):
    if path.is_file():
        source.update(path.relative_to(ROOT).as_posix().encode()+b'\0'+path.read_bytes())
identity = {'mode':a.mode, 'games':a.games, 'seed':a.seed, 'catalogSha256':hashlib.sha256(catalog).hexdigest(), 'sourceSha256':source.hexdigest()}
manifest = a.output/'run.json'
if manifest.exists() and json.loads(manifest.read_text()) != identity:
    raise SystemExit('Run identity changed: use a new output directory rather than mixing datasets.')
manifest.write_text(json.dumps(identity, indent=2)+'\n')
path = a.output/'catalog.json'
path.write_bytes(catalog)
subprocess.run([str(ROOT/'bot-engine/target/release/fullinfo_data'), str(path.resolve()), str(a.output.resolve()), str(a.games), str(a.seed), a.mode, str(a.threads)], check=True)

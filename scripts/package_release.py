#!/usr/bin/env python3
"""Package the binary, documentation and locked dependency notices."""
from pathlib import Path
import json
import subprocess
import sys
import tomllib
import zipfile

root = Path(__file__).resolve().parents[1]
target = sys.argv[1]
version = tomllib.loads((root / 'Cargo.toml').read_text())['package']['version']
name = 'druckwerk.exe' if 'windows' in target else 'druckwerk'
binary = root / 'target' / target / 'release' / name
out = root / 'dist' / f'druckwerk-{version}-{target}.zip'
out.parent.mkdir(exist_ok=True)
# Include all resolved crates, not only the target's active dependencies.
# This inventory and file discovery assist review; neither is a license audit.
metadata = json.loads(subprocess.check_output(
    ['cargo', 'metadata', '--locked', '--format-version', '1'], cwd=root))
resolved = {node['id'] for node in metadata['resolve']['nodes']}
packages = sorted((p for p in metadata['packages']
                   if p['id'] in resolved and p.get('source')),
                  key=lambda p: (p['name'], p['version'], p['id']))
report = []
with zipfile.ZipFile(
    out,
    'w',
    compression=zipfile.ZIP_DEFLATED,
    strict_timestamps=False,
) as z:
    z.write(binary, name)
    for file in ['README.md', 'LICENSE', 'NOTICE', 'LICENSE-LGPL-2.1',
                 'MANUAL.md', 'API.md', 'PROTOCOL.md', 'SECURITY.md',
                 'openapi.json', 'CHANGELOG.md',
                 'CONTRIBUTING.md', 'Cargo.lock']:
        z.write(root / file, file)
    for folder in ['templates', 'udev', 'assets']:
        for p in sorted((root / folder).rglob('*')):
            if p.is_file():
                z.write(p, p.relative_to(root))
    for i, pkg in enumerate(packages, 1):
        base = Path(pkg['manifest_path']).parent
        prefix = f"third-party/{i:03d}-{pkg['name']}-{pkg['version']}"
        notices = set()
        for p in base.rglob('*'):
            if not p.is_file():
                continue
            n = p.name.upper()
            if n.startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'COPYRIGHT', 'UNLICENSE', 'AUTHORS')) or any(
                part.upper() in ('LICENSES', 'LICENCES') for part in p.relative_to(base).parts[:-1]
            ):
                notices.add(p)
        if pkg.get('license_file'):
            p = base / pkg['license_file']
            if p.is_file():
                notices.add(p)
        for p in sorted(notices):
            z.write(p, f'{prefix}/{p.relative_to(base).as_posix()}')
        report.append({'name': pkg['name'], 'version': pkg['version'],
                       'source': pkg['source'], 'repository': pkg.get('repository'),
                       'license': pkg.get('license'), 'license_file': pkg.get('license_file'),
                       'notices': [f'{prefix}/{p.relative_to(base).as_posix()}' for p in sorted(notices)],
                       'manual_review_required': not bool(notices) or not bool(pkg.get('license'))})
    z.writestr('third-party/inventory.json', json.dumps(report, indent=2, ensure_ascii=True) + '\n')
print(out)

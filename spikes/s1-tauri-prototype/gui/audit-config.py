import argparse
from pathlib import Path
import subprocess
import tomllib


GUI = Path(__file__).resolve().parent
ROOT = GUI.parents[2]
BUILD_LICENSES = {
    'cssparser': ('0.38.0', 'MPL-2.0'),
    'cssparser-macros': ('0.7.0', 'MPL-2.0'),
    'dtoa-short': ('0.3.5', 'MPL-2.0'),
    'selectors': ('0.41.0', 'MPL-2.0'),
    'foldhash': ('0.2.0', 'Zlib'),
    'target-lexicon': ('0.13.5', 'Apache-2.0 WITH LLVM-exception'),
}

# Exact old versions required by Tauri's platform-dependent graph. These entries
# affect only duplicate-version reporting. Cargo-deny still audits each package.
TAURI_DUPLICATES = (
    'base64@0.21.7', 'base64@0.22.1',
    'core-graphics@0.24.0',
    'getrandom@0.2.15', 'getrandom@0.3.4',
    'objc2@0.5.2', 'objc2-foundation@0.2.2', 'objc2-quartz-core@0.2.2',
    'system-deps@7.0.8',
    'windows-sys@0.59.0', 'windows-targets@0.52.6',
    'windows_aarch64_msvc@0.52.6', 'windows_x86_64_gnu@0.52.6', 'windows_x86_64_msvc@0.52.6',
)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    base = (ROOT / 'deny.toml').read_text(encoding='utf-8')
    targets = tomllib.loads(base)['graph']['targets']
    forbidden_runtime = {'option-ext', *BUILD_LICENSES}
    for target in targets:
        runtime = subprocess.check_output(
            ['cargo', 'tree', '--locked', '--manifest-path', str(GUI / 'Cargo.toml'),
             '--target', target, '--edges', 'normal,no-proc-macro', '--prefix', 'none', '--format', '{p}'],
            encoding='utf-8', cwd=ROOT,
        )
        runtime_packages = {line.split(maxsplit=1)[0] for line in runtime.splitlines() if line}
        forbidden = runtime_packages & forbidden_runtime
        if forbidden:
            raise RuntimeError(f'{target}: build-only license boundary violated by {sorted(forbidden)}')
    licenses = ''.join(
        f'\n[[licenses.exceptions]]\ncrate = "{crate}@{version}"\nallow = ["{license}"]\n'
        for crate, (version, license) in BUILD_LICENSES.items()
    )
    duplicates = ''.join(
        f'  {{ crate = "{crate}", reason = "S1 Tauri target dependency has an incompatible version range" }},\n'
        for crate in TAURI_DUPLICATES
    )
    if base.count('skip = [\n') != 1:
        raise RuntimeError('Expected one duplicate-version skip list in the repository config')
    config = base.replace('skip = [\n', 'skip = [\n' + duplicates, 1) + licenses
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(config, encoding='utf-8')
    print(f'Build-only license exceptions checked for {len(targets)} desktop targets')


if __name__ == '__main__':
    main()

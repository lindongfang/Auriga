import { spawnSync } from 'node:child_process';

const tests = [
  ['crates/plugins/auriga-plugin-codex/examples/daemon-live.mjs'],
  ['crates/plugins/auriga-plugin-pi/host/sdk-check.mjs'],
  ['crates/auriga-node/tests/phase-one.mjs'],
  ['crates/auriga-node/tests/stream-replay.mjs'],
  ['crates/auriga-node/tests/https-edge.mjs'],
  ['crates/auriga-node/tests/https-edge.mjs', '--http'],
  ['crates/auriga-node/tests/mobile-workbench.mjs'],
];

for (const args of tests) {
  console.log('\n> node ' + args.join(' '));
  const result = spawnSync(process.execPath, args, { stdio: 'inherit', windowsHide: true });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}
console.log('\nPassed ' + tests.length + ' integration runs. The 15-minute renewal test runs separately via npm run test:renewal.');

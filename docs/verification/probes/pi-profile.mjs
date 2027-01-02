import assert from 'node:assert/strict';
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

export const readJson = path => JSON.parse(readFileSync(path, 'utf8'));
export const discovery = process.argv.includes('--discovery');
const plugin = realpathSync.native(join(homedir(), '.pi', 'agent', 'npm', 'node_modules', 'pi-subagents'));
const pkg = readJson(join(plugin, 'package.json'));
assert.equal(pkg.name, 'pi-subagents');
assert.equal(pkg.version, '0.91.0');

export function configure(agent, enabled) {
  const file = join(agent, 'settings.json');
  writeFileSync(file, JSON.stringify({ ...readJson(file), packages: enabled ? [plugin] : [] }));
}

export function environment({ root, dir, agent }) {
  const sdk = readFileSync(join(root, 'current-version'), 'utf8').trim();
  assert.equal(sdk, '1.12.0');
  console.log('Pi', sdk, pkg.name, pkg.version, discovery ? 'auto' : 'explicit');
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => /^(systemroot|comspec|windir|path|pathext)$/i.test(k)));
  if (!discovery) {
    env.PI_SUBAGENTS_PI_CODING_AGENT_PACKAGE_ROOT =
      join(root, 'releases', sdk, 'node_modules', '@earendil-works', 'pi-coding-agent');
  }
  return {
    ...env, PI_MANAGED_INSTALL_ROOT: root, PI_CODING_AGENT_DIR: agent, PI_OFFLINE: '1',
    HOME: dir, USERPROFILE: dir, TMP: dir, TEMP: dir, APPDATA: dir, LOCALAPPDATA: dir,
  };
}

import { existsSync } from 'node:fs';
import { readdir } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const tscBin = resolve('node_modules/typescript/bin/tsc');

/**
 * 递归发现 `test/` 下所有 `*.test.mjs` 与 `*.test.js` 测试文件。
 * @param {string} testDir
 * @returns {Promise<string[]>}
 */
export async function discoverNodeTests(testDir = 'test') {
  if (!existsSync(testDir)) return [];
  const entries = await readdir(testDir, { withFileTypes: true });
  /** @type {string[]} */
  const files = [];
  for (const entry of entries) {
    const fullPath = join(testDir, entry.name);
    if (entry.isDirectory()) {
      files.push(...(await discoverNodeTests(fullPath)));
    } else if (/\.test\.(?:mjs|js|cjs)$/i.test(entry.name)) {
      files.push(fullPath);
    }
  }
  return files.sort();
}

/**
 * 同步执行外部命令并在失败时立即终止。
 * @param {string} command
 * @param {string[]} args
 * @param {string} label
 */
function runStep(command, args, label) {
  const result = spawnSync(command, args, { stdio: 'inherit' });
  if (result.status !== 0) {
    console.error(`test step failed: ${label}`);
    process.exit(result.status ?? 1);
  }
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const nodeTests = await discoverNodeTests('test');
  if (nodeTests.length === 0) {
    console.error('no Node test files discovered under test/');
    process.exit(1);
  }

  // 当通过 `npm run verify`（先 build 后 test）运行时直接复用最新产物；单独跑 `npm test` 时确保编译就绪
  runStep(process.execPath, [tscBin, '--build', 'tsconfig.json'], 'ensure TS workspaces compiled for tests');
  runStep('cargo', ['test', '--locked', '--workspace'], 'Rust workspace unit & contract tests');
  runStep(process.execPath, ['--test', ...nodeTests], `Node tests (${nodeTests.length} files)`);
}

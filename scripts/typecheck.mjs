import { readFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { join, resolve } from 'node:path';
import {
  discoverWorkspaceDirs,
  findMissingWorkspaceTsconfigReferences,
} from './dependency-check.mjs';

const tscBin = resolve('node_modules/typescript/bin/tsc');

/**
 * 执行 TypeScript 编译器检查并在失败时直接返回非零退出码。
 * @param {string[]} args
 * @param {string} label
 */
function runTsc(args, label) {
  const result = spawnSync(process.execPath, [tscBin, ...args], {
    stdio: 'inherit',
  });
  if (result.status !== 0) {
    console.error(`typecheck failed: ${label}`);
    process.exit(result.status ?? 1);
  }
}

// 校验所有包含 tsconfig.json 的真实 npm workspace 均已纳入根 tsconfig.json 的 references（按实际配置文件路径比较）
const rootDir = process.cwd();
const rootPkg = JSON.parse(await readFile(join(rootDir, 'package.json'), 'utf8'));
const rootTsconfig = JSON.parse(await readFile(join(rootDir, 'tsconfig.json'), 'utf8'));
const workspaceDirs = await discoverWorkspaceDirs(
  rootDir,
  Array.isArray(rootPkg.workspaces) ? rootPkg.workspaces : []
);
const missingRefs = findMissingWorkspaceTsconfigReferences(rootDir, workspaceDirs, rootTsconfig);
if (missingRefs.length > 0) {
  console.error('typecheck workspace coverage failed:\n' + missingRefs.join('\n'));
  process.exit(1);
}

runTsc(['--build', 'tsconfig.json'], 'workspace TypeScript projects');
runTsc(['--noEmit', '-p', 'tsconfig.scripts.json'], 'scripts and tests JS typecheck');
console.log(`typecheck passed for ${workspaceDirs.length} workspaces, scripts, and tests`);

import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { extname, join } from 'node:path';

const roots = ['packages', 'apps', 'scripts', 'test'];
const ignoredDirs = new Set(['node_modules', 'dist', 'target', '.git']);
const jsExtensions = new Set(['.js', '.mjs']);
const tsExtensions = new Set(['.ts', '.tsx']);
const forbiddenEscapeMarkers = ['@ts' + '-ignore', '@ts' + '-nocheck', 'eslint' + '-disable'];

/**
 * 递归收集 JS/TS 源码文件。
 * @param {string} directory
 * @returns {Promise<string[]>}
 */
async function collectFiles(directory) {
  if (!existsSync(directory)) return [];
  const entries = await readdir(directory, { withFileTypes: true });
  /** @type {string[]} */
  const files = [];
  for (const entry of entries) {
    if (ignoredDirs.has(entry.name)) continue;
    const fullPath = join(directory, entry.name);
    if (entry.isDirectory()) {
      files.push(...(await collectFiles(fullPath)));
    } else {
      const ext = extname(entry.name);
      if (jsExtensions.has(ext) || tsExtensions.has(ext)) {
        files.push(fullPath);
      }
    }
  }
  return files;
}

const files = (await Promise.all(roots.map(collectFiles))).flat().sort();
/** @type {string[]} */
const failures = [];

for (const file of files) {
  const ext = extname(file);
  if (jsExtensions.has(ext)) {
    const syntaxCheck = spawnSync(process.execPath, ['--check', file], { encoding: 'utf8' });
    if (syntaxCheck.status !== 0) {
      failures.push(`${file}\n${syntaxCheck.stderr.trim()}`);
    }
  }

  const source = await readFile(file, 'utf8');
  if (/\beval\s*\(/.test(source)) failures.push(`${file}: eval is not allowed`);
  if (/\bnew\s+Function\s*\(/.test(source)) {
    failures.push(`${file}: dynamic Function is not allowed`);
  }
  for (const marker of forbiddenEscapeMarkers) {
    if (source.includes(marker)) {
      failures.push(`${file}: forbidden lint/type bypass marker "${marker}"`);
    }
  }
}

const clippy = spawnSync(
  'cargo',
  ['clippy', '--locked', '--workspace', '--all-targets', '--', '-D', 'warnings'],
  { encoding: 'utf8' }
);
if (clippy.status !== 0) {
  const details = [clippy.stdout, clippy.stderr].filter(Boolean).join('\n').trim();
  failures.push(`cargo clippy failed:\n${details}`);
}

if (failures.length > 0) {
  console.error(failures.join('\n'));
  process.exitCode = 1;
} else {
  console.log(`lint passed for ${files.length} JS/TS files + cargo clippy (--locked --all-targets)`);
}

import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { extname, join } from 'node:path';

const roots = ['crates', 'packages', 'apps', 'scripts', 'test', 'docs', '.github'];
const rootFiles = [
  'README.md',
  'AGENTS.md',
  'Cargo.toml',
  'package.json',
  'tsconfig.base.json',
  'tsconfig.json',
  'tsconfig.scripts.json',
];
const ignoredDirs = new Set(['node_modules', 'dist', 'target', '.git']);
const textExtensions = new Set([
  '.ts',
  '.tsx',
  '.mts',
  '.cts',
  '.js',
  '.mjs',
  '.cjs',
  '.jsx',
  '.json',
  '.webmanifest',
  '.html',
  '.htm',
  '.md',
  '.yml',
  '.yaml',
  '.toml',
]);

/**
 * 递归收集待检查格式的文本与配置文件（`.rs` 源码由 `cargo fmt` 单独校验）。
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
    } else if (textExtensions.has(extname(entry.name).toLowerCase())) {
      files.push(fullPath);
    }
  }
  return files;
}

const collected = (await Promise.all(roots.map(collectFiles))).flat();
const existingRootFiles = rootFiles.filter((file) => existsSync(file));
const files = [...new Set([...existingRootFiles, ...collected])].sort();

/** @type {string[]} */
const errors = [];
for (const file of files) {
  const content = await readFile(file, 'utf8');
  const lines = content.split(/\r?\n/);
  if (!content.endsWith('\n')) errors.push(`${file}: missing final newline`);
  if (lines.some((line) => /[ \t]+$/.test(line))) errors.push(`${file}: trailing whitespace`);
  if (content.includes('\u0000')) errors.push(`${file}: NUL byte`);
}

const rustFmt = spawnSync('cargo', ['fmt', '--all', '--', '--check'], { encoding: 'utf8' });
if (rustFmt.status !== 0) {
  const details = [rustFmt.stdout, rustFmt.stderr].filter(Boolean).join('\n').trim();
  errors.push(`cargo fmt check failed:\n${details}`);
}

if (errors.length > 0) {
  console.error(errors.join('\n'));
  process.exitCode = 1;
} else {
  console.log(`format check passed for ${files.length} text/config files + Rust workspace`);
}

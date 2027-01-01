import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { extname, join } from 'node:path';

const roots = ['crates', 'packages', 'apps', 'scripts', 'test', '.github'];
const rootFiles = ['Cargo.toml', 'package.json'];
const ignoredDirs = new Set(['node_modules', 'dist', 'target', '.git']);
const extensions = new Set([
  '.rs',
  '.ts',
  '.tsx',
  '.mts',
  '.cts',
  '.js',
  '.mjs',
  '.cjs',
  '.jsx',
  '.html',
  '.htm',
  '.json',
  '.toml',
  '.yml',
  '.yaml',
]);
const patterns = [
  /-----BEGIN (?:RSA|EC|OPENSSH|PRIVATE) KEY-----/,
  /\bAKIA[0-9A-Z]{16}\b/,
  /\bgh[pousr]_[A-Za-z0-9_]{20,}\b/,
  /(?:password|passwd|secret|token|api[_-]?key)\s*[:=]\s*["'`](?!<|REPLACE|EXAMPLE|example)/i,
];

/**
 * 递归收集待扫描密钥的项目文件。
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
    } else if (extensions.has(extname(entry.name).toLowerCase())) {
      files.push(fullPath);
    }
  }
  return files;
}

const collected = (await Promise.all(roots.map(collectFiles))).flat();
const files = [...new Set([...rootFiles.filter((f) => existsSync(f)), ...collected])].sort();
/** @type {string[]} */
const findings = [];

for (const file of files) {
  const content = await readFile(file, 'utf8');
  for (const pattern of patterns) {
    if (pattern.test(content)) findings.push(`${file}: matched ${pattern}`);
  }
}

if (findings.length > 0) {
  console.error(findings.join('\n'));
  process.exitCode = 1;
} else {
  console.log(`secret scan passed for ${files.length} project files`);
}

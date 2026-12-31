import { readdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';

const roots = ['src', 'scripts', 'test'];
const extensions = new Set(['.js', '.mjs']);

/** @param {string} directory @returns {Promise<string[]>} */
async function collectFiles(directory) {
  const entries = await readdir(directory, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...await collectFiles(path));
    else if (extensions.has(path.slice(path.lastIndexOf('.')))) files.push(path);
  }
  return files;
}

const files = (await Promise.all(roots.map(collectFiles))).flat().sort();
const failures = [];
for (const file of files) {
  const result = spawnSync(process.execPath, ['--check', file], { encoding: 'utf8' });
  if (result.status !== 0) failures.push(`${file}\n${result.stderr.trim()}`);
  const source = await readFile(file, 'utf8');
  if (/\beval\s*\(/.test(source)) failures.push(`${file}: eval is not allowed`);
  if (/\bnew\s+Function\s*\(/.test(source)) failures.push(`${file}: dynamic Function is not allowed`);
}
if (failures.length > 0) {
  console.error(failures.join('\n'));
  process.exitCode = 1;
} else {
  console.log(`lint passed for ${files.length} source files`);
}

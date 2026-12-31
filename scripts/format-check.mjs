import { readFile } from 'node:fs/promises';
import { readdir } from 'node:fs/promises';
import { join } from 'node:path';

const roots = ['src', 'scripts', 'test'];
const textExtensions = new Set(['.js', '.mjs']);

/** @param {string} directory @returns {Promise<string[]>} */
async function collectFiles(directory) {
  const entries = await readdir(directory, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...await collectFiles(path));
    else if (textExtensions.has(path.slice(path.lastIndexOf('.')))) files.push(path);
  }
  return files;
}

const files = (await Promise.all(roots.map(collectFiles))).flat().sort();
const errors = [];
for (const file of files) {
  const content = await readFile(file, 'utf8');
  const lines = content.split(/\r?\n/);
  if (!content.endsWith('\n')) errors.push(`${file}: missing final newline`);
  if (lines.some((line) => /[ \t]+$/.test(line))) errors.push(`${file}: trailing whitespace`);
  if (content.includes('\u0000')) errors.push(`${file}: NUL byte`);
}
if (errors.length > 0) {
  console.error(errors.join('\n'));
  process.exitCode = 1;
} else {
  console.log(`format check passed for ${files.length} source files`);
}

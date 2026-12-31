import { readdir, readFile } from 'node:fs/promises';
import { join, extname } from 'node:path';

const roots = ['src', 'scripts', 'test', '.github'];
const extensions = new Set(['.js', '.mjs', '.json', '.yml', '.yaml']);
const patterns = [
  /-----BEGIN (?:RSA|EC|OPENSSH|PRIVATE) KEY-----/,
  /\bAKIA[0-9A-Z]{16}\b/,
  /\bgh[pousr]_[A-Za-z0-9_]{20,}\b/,
  /(?:password|passwd|secret|token|api[_-]?key)\s*[:=]\s*["'`](?!<|REPLACE|EXAMPLE|example)/i
];

/** @param {string} directory @returns {Promise<string[]>} */
async function collectFiles(directory) {
  const entries = await readdir(directory, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) files.push(...await collectFiles(path));
    else if (extensions.has(extname(path))) files.push(path);
  }
  return files;
}

const files = (await Promise.all(roots.map(collectFiles))).flat().sort();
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

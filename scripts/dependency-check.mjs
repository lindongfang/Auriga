import { existsSync } from 'node:fs';
import { readFile } from 'node:fs/promises';

const packagePath = 'package.json';
const lockPath = 'package-lock.json';
const pkg = JSON.parse(await readFile(packagePath, 'utf8'));
const lockExists = existsSync(lockPath);
const lock = lockExists ? JSON.parse(await readFile(lockPath, 'utf8')) : {};
const root = lock.packages?.[''];
const errors = [];
if (!lockExists) errors.push('package-lock.json is missing');
if (!root) errors.push('package-lock.json has no root package entry');
if ((lock.lockfileVersion ?? 0) < 3) errors.push('package-lock.json must use lockfileVersion 3 or newer');
if (root && (root.name !== pkg.name || root.version !== pkg.version)) errors.push('package.json and package-lock.json metadata differ');
for (const field of ['dependencies', 'devDependencies', 'optionalDependencies']) {
  const expected = pkg[field] ?? {};
  const actual = root?.[field] ?? {};
  if (JSON.stringify(expected) !== JSON.stringify(actual)) errors.push(`${field} differs between package.json and package-lock.json`);
  for (const name of Object.keys(expected)) {
    const spec = expected[name];
    if (/^(git|git\+|https?:|file:)/.test(spec)) errors.push(`${field}.${name} uses an unfixed external source`);
  }
}
if (errors.length > 0) {
  console.error(errors.join('\n'));
  process.exitCode = 1;
} else {
  console.log(`dependency and lockfile check passed (${Object.keys(pkg.devDependencies ?? {}).length} dev dependencies)`);
}

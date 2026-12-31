import test from 'node:test';
import assert from 'node:assert/strict';
import { getProjectMetadata } from '../src/index.js';

test('project metadata exposes the initialized project identity', () => {
  assert.deepEqual(getProjectMetadata(), {
    name: 'auriga',
    version: '0.1.0'
  });
});

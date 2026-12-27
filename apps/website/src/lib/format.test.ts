import { test } from 'node:test';
import assert from 'node:assert/strict';
import { percent } from './format.ts';

test('a part never rounds up to all of it', () => {
  assert.deepEqual([0, 15, 72.45, 99.6, 99.992, 100, 233.4, -99.99].map(percent), ['0%', '15%', '72.5%', '99.6%', '99.9%', '100%', '233%', '-99.9%']);
});

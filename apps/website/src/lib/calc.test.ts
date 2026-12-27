import { test } from 'node:test';
import assert from 'node:assert/strict';
import { estimate } from './calc.ts';

const price = { input: 4, output: 20, cache_read: 0.4 };
const near = (a: number, b: number) => assert.ok(Math.abs(a - b) < 1e-9, `${a} != ${b}`);

test('only the input side shrinks', () => {
  const r = estimate(price, { input: 10e6, output: 1e6, cached: 100e6, compression: 25 });
  near(r.original, 40 + 40 + 20);
  near(r.optimized, 60 + 20);
  near(r.monthly, 20);
  near(r.annual, 240);
  near(r.extraCapacity, 0.25);
});
test('a model without a cached price bills cached tokens as input', () => {
  near(estimate({ input: 2, output: 0 }, { input: 0, output: 0, cached: 1e6, compression: 0 }).original, 2);
});
test('bad input never produces NaN, negative money or a divide by zero', () => {
  for (const u of [
    { input: NaN, output: -5, cached: Infinity, compression: 50 },
    { input: 1e6, output: 0, cached: 0, compression: 100 },
    { input: 1e6, output: 0, cached: 0, compression: 500 },
    { input: 0, output: 0, cached: 0, compression: 0 },
  ]) for (const v of Object.values(estimate(price, u))) assert.ok(Number.isFinite(v) && v >= 0);
});

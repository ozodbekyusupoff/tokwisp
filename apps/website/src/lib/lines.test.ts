import { test } from 'node:test';
import assert from 'node:assert/strict';
import { keptLines, targets } from './lines.ts';

test('kept lines are matched in order, each target line once', () => {
  assert.deepEqual(keptLines('a\nb\na\n\nerror: x\na', '  a\nerror: x'), [true, false, false, false, true, false]);
});
test('an early match of a common line does not hide the lines after it', () => {
  assert.deepEqual(keptLines('tax\nerror 1\nerror 2\ntax', 'error 1\nerror 2\ntax'), [false, true, true, true]);
});
test('a repeat note does not hide the line it belongs to', () => {
  assert.deepEqual(keptLines('x 1\nx 2\nend', 'x 1 (×2 similar, last x 2)\nend'), [true, false, true]);
});
test('a summary line the engine wrote matches nothing', () => {
  assert.deepEqual(keptLines('ok 1\nok 2', '[2 passed]'), [false, false]);
});
test('colour codes do not make a surviving line look left out', () => {
  assert.deepEqual(keptLines('\u001b[31merror\u001b[0m: boom\n\u001b[32mok\u001b[0m', 'error: boom'), [true, false]);
});
test('every kept line points at its own line in the result', () => {
  const from = ['a', 'x', 'b', 'a'], to = ['a', '… 1 line', 'b (×2)', 'a'];
  assert.deepEqual(targets(from, to, keptLines(from.join('\n'), to.join('\n'))), [0, -1, 2, 3]);
});

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { drawn } from './diagram.ts';

const guides = new URL('../../../../docs/guide/', import.meta.url);

test('every Mermaid block has a drawing with the same labels', () => {
  let seen = 0;
  for (const name of readdirSync(guides)) {
    const blocks = [...readFileSync(new URL(name, guides), 'utf8').matchAll(/```mermaid\n([\s\S]*?)```/g)];
    if (!blocks.length) continue;
    assert.equal(blocks.length, 1, `${name}: one drawing per guide`);
    const svg = readFileSync(new URL(`../assets/diagrams/${name.replace(/\.md$/, '.svg')}`, import.meta.url), 'utf8');
    const text = svg.replace(/<(title|desc)[\s\S]*?<\/\1>/g, '').replace(/<[^>]+>/g, '').replace(/\s+/g, ' ');
    const labels = [...blocks[0]![1]!.matchAll(/\[\(?([^\])]+)\)?\]|\(\(?([^()"]+)\)|-- "?([^"\n]+?)"? -->/g)].map((m) => (m[1] ?? m[2] ?? m[3])!);
    assert.ok(labels.length > 9, `${name}: labels were found`);
    for (const label of labels) { assert.ok(text.includes(label), `${name}: "${label}" is not in the drawing`); seen++; }
  }
  assert.ok(seen > 0);
});
test('the block is replaced, other code stays, and a missing drawing stops the build', () => {
  const html = '<pre class="language-sh" data-language="sh">a</pre><pre class="x" data-language="mermaid"><code>b</code></pre>';
  assert.equal(drawn(html, '<svg/>'), '<pre class="language-sh" data-language="sh">a</pre><figure><svg/></figure>');
  assert.throws(() => drawn(html, undefined));
  assert.equal(drawn('<p>c</p>', undefined), '<p>c</p>');
});

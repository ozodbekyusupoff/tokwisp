// Subsets the three self-hosted fonts and prints the metric overrides used by the fallback faces in global.css.
import { readFile, writeFile } from 'node:fs/promises';
import subsetFont from 'subset-font';
import * as fontkit from 'fontkit';

const text = Array.from({ length: 95 }, (_, i) => String.fromCharCode(32 + i)).join('') +
  '\u00a0©·×–—‘’“”•›…→←↑↓−≈≤≥✓✗éüö€';
const fonts = [
  ['geist', 'geist-latin-wght-normal', { min: 400, max: 700 }],
  ['inter', 'inter-latin-wght-normal', { min: 400, max: 600 }],
  ['jetbrains-mono', 'jetbrains-mono-latin-wght-normal', { min: 400, max: 600 }],
];
for (const [name, file, wght] of fonts) {
  const src = await readFile(`node_modules/@fontsource-variable/${name}/files/${file}.woff2`);
  const out = await subsetFont(src, text, { targetFormat: 'woff2', variationAxes: { wght } });
  await writeFile(`src/assets/fonts/${name}.woff2`, out);
  const f = fontkit.create(src);
  const sample = 'the quick brown fox jumps over the lazy dog etaoin shrdlu';
  const width = f.layout(sample).advanceWidth / f.unitsPerEm;
  console.log(name, src.length, '->', out.length, JSON.stringify({ width: +width.toFixed(4), ascent: f.ascent / f.unitsPerEm, descent: f.descent / f.unitsPerEm, lineGap: f.lineGap / f.unitsPerEm }));
}
for (const p of ['/System/Library/Fonts/Supplemental/Arial.ttf', '/System/Library/Fonts/Supplemental/Courier New.ttf']) {
  try {
    const f = fontkit.create(await readFile(p));
    console.log(p, f.layout('the quick brown fox jumps over the lazy dog etaoin shrdlu').advanceWidth / f.unitsPerEm);
  } catch { /* only needed when the overrides are recalculated */ }
}

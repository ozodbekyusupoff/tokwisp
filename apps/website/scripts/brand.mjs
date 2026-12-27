// Generates every file in assets/branding and the copies the site serves from public/.
import { mkdir, readFile, writeFile, copyFile } from 'node:fs/promises';
import * as fontkit from 'fontkit';
import { chromium } from 'playwright-core';

const out = new URL('../../../assets/branding/', import.meta.url);
const pub = new URL('../public/', import.meta.url);
await mkdir(out, { recursive: true });

const C = { bg: '#08090D', violet: '#A78BFA', deep: '#8B5CF6', text: '#F5F7FA', muted: '#9399A8' };
const mark = (line, dot) =>
  `<g fill="none" stroke="${line}" stroke-width="8" stroke-linecap="round"><path d="M8 12h29a20 20 0 0 1 0 40"/><path d="M8 25.5h22"/><path d="M8 39h12"/></g><circle cx="23" cy="52" r="6" fill="${dot}"/>`;
const svg = (w, h, body, label = 'TokWisp') =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" role="img" aria-label="${label}">${body}</svg>\n`;

const geist = fontkit.create(await readFile(new URL('../node_modules/@fontsource-variable/geist/files/geist-latin-wght-normal.woff2', import.meta.url)));
function textPath(str, size, x, y, wght = 600, tracking = -0.035) {
  const face = geist.getVariation({ wght });
  const k = size / face.unitsPerEm;
  let d = '';
  for (const { path, advanceWidth } of face.layout(str).glyphs) {
    d += path.scale(k, -k).translate(x, y).toSVG();
    x += advanceWidth * k + tracking * size;
  }
  return { d: d.replace(/\d+\.\d+/g, (n) => String(+(+n).toFixed(2))), end: x - tracking * size };
}
const word = textPath('TokWisp', 50, 78, 50);
const W = Math.ceil(word.end) + 4;
const wordmark = (line, dot, ink) => svg(W, 64, mark(line, dot) + `<path fill="${ink}" d="${word.d}"/>`);

const favicon = svg(64, 64, `<rect width="64" height="64" rx="14" fill="${C.bg}"/><g transform="translate(6.5 6.4) scale(.8)">${mark(C.violet, C.text)}</g>`);
const files = {
  'logomark.svg': svg(64, 64, mark(C.violet, C.text)),
  'logomark-light.svg': svg(64, 64, mark('#6D28D9', C.bg)),
  'logomark-mono.svg': svg(64, 64, mark('currentColor', 'currentColor')),
  'wordmark-dark.svg': wordmark(C.violet, C.text, C.text),
  'wordmark-light.svg': wordmark('#6D28D9', C.bg, C.bg),
  'wordmark-mono.svg': wordmark('currentColor', 'currentColor', 'currentColor'),
  'favicon.svg': favicon,
};
for (const [name, body] of Object.entries(files)) await writeFile(new URL(name, out), body);

const browser = await chromium.launch({ channel: 'chrome' });
const font = (await readFile(new URL('../src/assets/fonts/geist.woff2', import.meta.url))).toString('base64');
async function shot(name, width, height, body, transparent = false) {
  const page = await browser.newPage({ viewport: { width, height } });
  await page.setContent(`<style>@font-face{font-family:G;src:url(data:font/woff2;base64,${font});font-weight:400 700}
    *{margin:0;box-sizing:border-box}body{width:${width}px;height:${height}px;overflow:hidden;position:relative;font-family:G;color:${C.text};background:${transparent ? 'transparent' : C.bg}}
    svg{display:block}</style>${body}`);
  await page.evaluate(() => document.fonts.ready);
  const png = await page.screenshot({ omitBackground: transparent });
  await page.close();
  if (name) await writeFile(new URL(name, out), png);
  return png;
}

function poster(w, h, { title, sub, titleSize, x, top, size }) {
  const art = `<svg viewBox="4 8 58 50" width="${size}" style="position:absolute;right:${x}px;top:${(h - size * (50 / 58)) / 2}px">${mark(C.deep, C.text)}</svg>`;
  return `${art}<div style="position:absolute;left:${x}px;top:${top}px"><div style="width:${titleSize * 2.7}px;margin-left:-${titleSize * 0.06}px">${wordmark(C.violet, C.text, C.text)}</div>
    <h1 style="font-weight:600;font-size:${titleSize}px;line-height:1.02;letter-spacing:-.045em;margin-top:${titleSize * 0.75}px;white-space:nowrap">${title}</h1>
    <p style="font-size:${titleSize * 0.31}px;line-height:1.45;color:${C.muted};margin-top:${titleSize * 0.36}px">${sub}</p></div>`;
}
const title = 'Fewer tokens.<br>Same intelligence.';
const sub = 'A local-first token optimizer for AI coding agents.<br>Free and open source, MIT.';
await shot('social-preview.png', 1280, 640, poster(1280, 640, { title, sub, titleSize: 84, x: 80, top: 122, size: 330 }));
await shot('og.png', 1200, 630, poster(1200, 630, { title, sub, titleSize: 78, x: 76, top: 128, size: 310 }));
await shot('github-banner.png', 1600, 480, poster(1600, 480, { title, sub: sub.replace('<br>', ' '), titleSize: 76, x: 88, top: 82, size: 360 }));
await shot('npm-banner.png', 1280, 320, poster(1280, 320, { title: 'Fewer tokens. Same intelligence.', sub: 'npx -y github:ozodbekyusupoff/tokwisp init', titleSize: 52, x: 64, top: 66, size: 200 }));

const icon = (s, pad = 0.2) => `<div style="width:${s}px;height:${s}px;background:${C.bg};padding:${s * pad}px"><svg viewBox="0 0 64 64" width="100%">${mark(C.violet, C.text)}</svg></div>`;
await shot('apple-touch-icon.png', 180, 180, icon(180));
await shot('npm-icon.png', 512, 512, icon(512));

// ICO container holding PNG images, the format every current browser reads.
const sizes = [16, 32, 48];
const pngs = [];
for (const s of sizes) pngs.push(await shot(null, s, s, `<div style="width:${s}px;height:${s}px">${s === 16 ? svg(64, 64, `<rect width="64" height="64" rx="12" fill="${C.bg}"/><g transform="translate(3 3) scale(.91)">${mark(C.violet, C.text)}</g>`) : favicon}</div>`, true));
const head = Buffer.alloc(6 + 16 * sizes.length);
head.writeUInt16LE(1, 2);
head.writeUInt16LE(sizes.length, 4);
let offset = head.length;
sizes.forEach((s, i) => {
  const at = 6 + 16 * i;
  head[at] = s; head[at + 1] = s;
  head.writeUInt16LE(1, at + 4);
  head.writeUInt16LE(32, at + 6);
  head.writeUInt32LE(pngs[i].length, at + 8);
  head.writeUInt32LE(offset, at + 12);
  offset += pngs[i].length;
});
await writeFile(new URL('favicon.ico', out), Buffer.concat([head, ...pngs]));
await browser.close();

for (const f of ['favicon.svg', 'favicon.ico', 'apple-touch-icon.png', 'og.png', 'logomark.svg']) await copyFile(new URL(f, out), new URL(f, pub));
console.log('brand assets written');

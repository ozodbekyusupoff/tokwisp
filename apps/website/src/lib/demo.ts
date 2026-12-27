import type { Result, Sample } from './types.ts';
import { COLOR, ease, fit, still } from './canvas.ts';
import { int, pct, percent } from './format.ts';
import { note, summary } from './summary.ts';
import { bare, keptLines, targets } from './lines.ts';

interface Shown { origin?: string; command: string; exit_code: number; original: string; optimized: string; result: Omit<Result, 'text'> }

type Compress = (text: string, command: string, exit_code: number, mode: string) => string;

const root = document.querySelector<HTMLElement>('[data-demo]')!;
const el = <T extends HTMLElement>(name: string) => root.querySelector<T>(`[data-${name}]`)!;
const list = root.querySelector<HTMLElement>('[role=tablist]')!;
const shownPanel = document.getElementById('demo-shown')!;
const view = el('view'), none = el('none'), strip = el<HTMLCanvasElement>('strip');
const form = root.querySelector('form')!;
const status = el('status');
const cache = new Map<string, Promise<Sample>>();
let current: { from: number[]; to: number[]; target: number[]; max: number } | null = null; // line lengths
let raf = 0;

const isError = (l: string) => /\b(error|fail(ed|ure)?|panic(ked)?|exception|fatal)\b|✗|✕|^\s*E\s/i.test(l);

function paint(pane: HTMLElement, lines: string[], kept?: boolean[]) {
  const out = document.createDocumentFragment();
  let i = 0;
  // Neighbouring lines with the same look share one element, so long logs stay light.
  while (i < lines.length) {
    const look = (n: number) => (kept && !kept[n] ? 'opacity-55' : isError(bare(lines[n]!)) ? 'text-secondary' : '');
    const cls = look(i);
    let j = i + 1;
    while (j < lines.length && look(j) === cls) j++;
    const span = document.createElement('span');
    if (cls) span.className = cls;
    span.textContent = lines.slice(i, j).join('\n') + (j < lines.length ? '\n' : '');
    out.append(span);
    i = j;
  }
  pane.replaceChildren(out);
  pane.scrollTop = 0;
}

/** Every line is a bar. Lines that survived are joined to where they ended up. */
function drawStrip(k: number) {
  if (!current || !strip.clientWidth) return;
  const { c, w: full, h } = fit(strip);
  const pad = 14, w = full - 2 * pad;
  c.translate(pad, 0);
  const { from, to, target, max } = current;
  const top = 48, H = h - top - 16;
  const pitch = Math.min(5, H / from.length);
  const bar = Math.max(0.6, pitch * 0.6);
  const col = w * 0.3;
  const width = (n: number) => (Math.min(n, max) / max) * col;
  const outTop = top + Math.max(0, (Math.min(H, from.length * pitch) - to.length * pitch) / 2) * k;
  // More bars than this would only be painted over each other.
  const every = (n: number) => Math.ceil(n / 800);
  const keptEvery = every(target.filter((t) => t >= 0).length), dropEvery = every(from.length), toEvery = every(to.length);
  c.lineWidth = Math.max(0.5, Math.min(1, pitch));
  let n = 0;
  from.forEach((l, i) => {
    const y = top + i * pitch;
    if (target[i]! < 0) {
      if (i % dropEvery) return;
      c.globalAlpha = 1 - 0.35 * k; c.fillStyle = COLOR.drop; c.fillRect(0, y, width(l), bar);
      return;
    }
    if (n++ % keptEvery) return;
    const y2 = outTop + target[i]! * pitch;
    c.globalAlpha = 1;
    c.fillStyle = COLOR.secondary;
    c.fillRect(0, y, width(l), bar);
    c.globalAlpha = 0.5 * k;
    c.strokeStyle = COLOR.primary;
    c.beginPath();
    c.moveTo(width(l) + 3, y + bar / 2);
    c.bezierCurveTo(w * 0.52, y, w * 0.48, y2, w - col - 4, y2 + bar / 2);
    c.stroke();
  });
  c.globalAlpha = k;
  c.fillStyle = COLOR.text;
  to.forEach((l, i) => { if (i % toEvery === 0) c.fillRect(w - col, outTop + i * pitch, Math.max(1, width(l)), bar); });
}

function play() {
  cancelAnimationFrame(raf);
  if (still.matches) return drawStrip(1);
  const t0 = performance.now();
  const tick = (now: number) => { const k = (now - t0) / 700; drawStrip(ease(k)); if (k < 1) raf = requestAnimationFrame(tick); };
  raf = requestAnimationFrame(tick);
}

function show(s: Shown) {
  const { result: r } = s;
  const from = s.original.replace(/\n$/, '').split('\n'), to = s.optimized.replace(/\n$/, '').split('\n');
  const kept = keptLines(from.join('\n'), to.join('\n'));
  const size = (l: string) => l.trimEnd().length;
  current = { from: from.map(size), to: to.map(size), target: targets(from, to, kept), max: from.reduce((n, l) => Math.max(n, Math.min(l.length, 120)), 40) };
  paint(el('original'), from, kept);
  paint(el('optimized'), to);
  el('cmd').textContent = s.command || 'pasted text';
  const facts = { ...r, exit_code: s.exit_code, origin: s.origin };
  el('note').textContent = note(facts);
  el('before').textContent = int(r.original_tokens);
  el('after').textContent = int(r.optimized_tokens);
  el('saved').textContent = percent(pct(r.original_tokens, r.optimized_tokens));
  el('steps').textContent = summary(facts, s.original, s.optimized);
  view.hidden = false;
  none.hidden = true;
  play();
}

const load = (id: string) => {
  if (!cache.has(id)) {
    const p = fetch(`/samples/${id}.json`).then((r) => { if (!r.ok) throw new Error(String(r.status)); return r.json() as Promise<Sample>; });
    p.catch(() => cache.delete(id));
    cache.set(id, p);
  }
  return cache.get(id)!;
};

let wanted = '';
async function open(id: string) {
  wanted = id;
  shownPanel.setAttribute('aria-labelledby', `demo-${id}`);
  if (id === 'own') { shownPanel.hidden = !own; if (own) show(own); return; }
  try {
    const s = await load(id);
    if (wanted === id) show({ ...s, result: s });
  } catch {
    if (wanted === id) { view.hidden = true; none.hidden = false; }
  }
}
list.addEventListener('tab', (e) => open((e as CustomEvent<HTMLElement>).detail.dataset.id!));

let own: Shown | null = null;
const LIMIT = 2_000_000;
// The engine is only downloaded when somebody uses it. The glob is empty when the build has no engine.
const engines = import.meta.glob<{ default: () => Promise<unknown>; compress: Compress }>('../wasm/tokwisp_wasm.js');
let engine: Promise<{ compress: Compress }> | null = null;
const loadEngine = () => (engine ??= (async () => {
  const get = Object.values(engines)[0];
  if (!get) throw new Error('missing');
  const m = await get();
  await m.default();
  return m;
})().catch((e) => { engine = null; throw e; }));

if (Object.keys(engines).length === 0) {
  status.textContent = 'The browser engine is not part of this build. Install TokWisp and use tw compress instead.';
  form.querySelector('button')!.disabled = true;
}
form.addEventListener('submit', async (e) => {
  e.preventDefault();
  const f = new FormData(form);
  const text = String(f.get('text'));
  if (!text.trim()) { status.textContent = 'Paste some output first.'; form.querySelector('textarea')!.focus(); return; }
  if (text.length > LIMIT) { status.textContent = `That is ${int(text.length)} characters and this page takes ${int(LIMIT)}. The installed command, tw compress, reads longer text.`; return; }
  status.textContent = 'Loading the engine…';
  try {
    const { compress } = await loadEngine();
    const command = String(f.get('command')).trim(), exit_code = Number(f.get('exit')) || 0;
    const t0 = performance.now();
    const r: Result = JSON.parse(compress(text, command, exit_code, String(f.get('mode'))));
    status.textContent = `Done in ${Math.max(0.1, performance.now() - t0).toFixed(1)} ms, in this tab.`;
    own = { command, exit_code, original: text, optimized: r.text, result: r };
    if (wanted === 'own') { shownPanel.hidden = false; show(own); }
  } catch {
    status.textContent = 'The engine could not start in this browser. The installed command does the same: tw compress.';
  }
});

new ResizeObserver(() => drawStrip(1)).observe(strip);
new IntersectionObserver(([e], io) => {
  if (!e!.isIntersecting) return;
  io.disconnect();
  if (!wanted) open(list.querySelector<HTMLElement>('[aria-selected=true]')!.dataset.id!);
}, { rootMargin: '200px' }).observe(root);

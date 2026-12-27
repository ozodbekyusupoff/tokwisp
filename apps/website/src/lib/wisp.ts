// The hero: real lines enter on the left. Dropped lines turn into token bars and ride the curl of the logo into a point.
// Kept lines cross untouched. The motion path is the logomark at scale.
import type { Scene } from './scenes.ts';
import { COLOR, ease, fit, still } from './canvas.ts';
import { int } from './format.ts';

const root = document.getElementById('wisp');
if (root) start(root);

function start(root: HTMLElement) {
  const scenes: Scene[] = JSON.parse(root.dataset.scenes!);
  const canvas = root.querySelector('canvas')!;
  const el = (name: string) => root.querySelector<HTMLElement>(`[data-${name}]`)!;
  const [elIn, elOut, elCmd, pause] = [el('in'), el('out'), el('cmd'), el('pause')];

  const STEP = 0.13, READ = 1.5, FLY = 2.4, HOLD = 3.2;
  let g: ReturnType<typeof layout>;
  let scene = 0, t = 0, last = 0, raf = 0;
  let visible = false, paused = false;

  function layout() {
    const { c, w, h } = fit(canvas);
    const wide = w >= 700;
    const size = wide ? 12.5 : 11;
    const row = wide ? 20 : 18;
    const r = wide ? Math.min(96, h * 0.29) : 46;
    const inH = wide ? h : h - 7 * row;
    c.font = `400 ${size}px "JetBrains Mono", ui-monospace, monospace`;
    c.letterSpacing = '0.01px'; // any spacing turns the font's ligatures off, so => stays =>
    const ch = c.measureText('M').width;
    return {
      c, w, h, wide, row, ch, r,
      slots: Math.floor((inH - 12) / row),
      inW: w * (wide ? 0.42 : 0.6),
      cx: wide ? w * 0.515 : w - r - 4, cy: inH / 2,
      outX: wide ? w * 0.655 : 0, outY: wide ? h * 0.5 - 3.5 * row : inH + row,
      outRows: wide ? 8 : 6,
    };
  }

  // Path of a dropped line: from its row to the top of the arc, half a turn, then left into the dot.
  function at(s: number, x0: number, y0: number): [number, number] {
    const { cx, cy, r } = g;
    const a = 0.5, b = 0.92;
    if (s <= a) {
      const u = s / a, v = 1 - u, dx = (cx - x0) * 0.55, y1 = cy - r;
      return [v ** 3 * x0 + 3 * v * v * u * (x0 + dx) + 3 * v * u * u * (cx - dx) + u ** 3 * cx, v ** 3 * y0 + 3 * v * v * u * y0 + 3 * v * u * u * y1 + u ** 3 * y1];
    }
    if (s <= b) { const q = -Math.PI / 2 + ((s - a) / (b - a)) * Math.PI; return [cx + r * Math.cos(q), cy + r * Math.sin(q)]; }
    return [cx - ((s - b) / (1 - b)) * r * 0.7, cy + r];
  }

  function draw() {
    const { c, w, h, row, ch, r, cx, cy } = g;
    const { lines, original_tokens, optimized_tokens } = scenes[scene]!;
    const end = lines.length * STEP + READ + FLY;
    const fade = 1 - ease((t - end - HOLD + 0.6) / 0.6);
    c.clearRect(0, 0, w, h);
    c.textBaseline = 'middle';
    c.lineCap = 'round';

    c.strokeStyle = COLOR.line;
    c.lineWidth = 2;
    c.beginPath();
    c.moveTo(cx - r * 0.55, cy - r);
    c.lineTo(cx, cy - r);
    c.arc(cx, cy, r, -Math.PI / 2, Math.PI / 2);
    c.stroke();

    let out = 0, gone = 0, pulse = 0;
    const maxChars = Math.floor(g.inW / ch) - 1;
    const outChars = Math.floor((w - g.outX) / ch);
    const paint = (front: boolean) => lines.forEach(([text, kept], i) => {
      if (kept !== front) return;
      const born = i * STEP;
      const rank = kept ? out++ : 0;
      const age = t - born;
      if (age < 0) return;
      const y0 = 10 + (i % g.slots) * row;
      // A row must be free again before the next line lands on it.
      const stay = Math.min(READ, g.slots * STEP - 0.35);
      const k = (age - stay) / FLY;
      const show = ease(age / 0.25) * fade;
      if (kept) {
        const m = ease(k * 1.25);
        const y1 = g.outY + Math.min(rank, g.outRows - 1) * row;
        if (rank >= g.outRows) return;
        const x = m * g.outX;
        c.globalAlpha = show;
        c.fillStyle = COLOR.text;
        const chars = Math.round(maxChars + (outChars - maxChars) * m);
        c.fillText(text.slice(0, chars), x, y0 + (y1 - y0) * m);
        return;
      }
      if (k >= 1) { gone++; return; }
      const morph = ease(k / 0.16);
      if (morph < 1) {
        c.globalAlpha = show * (1 - morph) * 0.72;
        c.fillStyle = COLOR.muted;
        c.fillText(text.slice(0, maxChars), 0, y0);
      }
      if (morph > 0) {
        const s = Math.max(0, (k - 0.1) / 0.9) ** 1.25;
        const textW = Math.min(text.length, maxChars) * ch;
        const indent = (text.length - text.trimStart().length) * ch;
        const x0 = Math.max(indent + 8, textW - 4);
        // The bar starts as long as its line and shortens as it goes: tail distance in path units.
        const len = 1 - s * 0.72;
        c.globalAlpha = show * morph * (s > 0.93 ? (1 - s) / 0.07 : 1);
        c.strokeStyle = s > 0.35 ? COLOR.secondary : COLOR.primary;
        c.lineWidth = 7 - 2 * s;
        c.beginPath();
        const [hx, hy] = at(s, x0, y0);
        c.moveTo(hx, hy);
        const back = 0.2 * len;
        for (let q = 1; q <= 10; q++) {
          const p = s - (back * q) / 10;
          if (p >= 0) c.lineTo(...at(p, x0, y0));
        }
        if (s < back) c.lineTo(indent + 4 + (x0 - indent - 4) * Math.min(1, s / back), y0);
        c.stroke();
        if (s > 0.9) pulse = Math.max(pulse, 1 - Math.abs(s - 0.97) / 0.07);
      }
    });
    paint(false);
    paint(true); // on top, so no bar crosses an error
    c.globalAlpha = 1;
    const dx = cx - r * 0.7;
    c.fillStyle = COLOR.secondary;
    c.globalAlpha = 0.12 + 0.16 * pulse;
    c.beginPath(); c.arc(dx, cy + r, 13 + 5 * pulse, 0, 7); c.fill();
    c.globalAlpha = 1;
    c.fillStyle = COLOR.text;
    c.beginPath(); c.arc(dx, cy + r, 5.5 + 1.5 * pulse, 0, 7); c.fill();

    const drops = lines.length - out;
    const arrived = Math.min(1, t / (lines.length * STEP));
    elIn.textContent = int(original_tokens * arrived);
    elOut.textContent = int(optimized_tokens * (drops ? Math.min(1, gone / drops) : 1));
    return end + HOLD;
  }

  function frame(now: number) {
    // Long gaps (tab switch, slow frame) advance the scene by at most one ordinary step.
    t += Math.min(0.05, (now - last) / 1000);
    last = now;
    if (t > draw()) { t = 0; scene = (scene + 1) % scenes.length; elCmd.textContent = scenes[scene]!.command; el('origin').textContent = scenes[scene]!.origin; }
    raf = requestAnimationFrame(frame);
  }
  // The best moment for a still picture: many kept lines have arrived and none is halfway.
  function quiet({ lines }: Scene) {
    let best = 0, score = -Infinity;
    for (let at = lines.length * STEP * 0.5; at < lines.length * STEP + READ + FLY; at += 0.1) {
      let s = 0;
      lines.forEach(([, kept], i) => {
        const k = (at - i * STEP - Math.min(READ, g.slots * STEP - 0.35)) / FLY * 1.25;
        if (kept) s += k >= 1 ? 3 : k > 0 ? -3 : 0;
        else if (k > 0 && k < 1.2) s += 0.5;
      });
      if (s > score) { score = s; best = at; }
    }
    return best;
  }
  function run() {
    cancelAnimationFrame(raf);
    if (still.matches) {
      // One composed frame: some lines waiting, some in the curl, some already through.
      scene = 0;
      t = quiet(scenes[0]!);
      draw();
      elIn.textContent = int(scenes[0]!.original_tokens);
      elOut.textContent = int(scenes[0]!.optimized_tokens);
    } else if (visible && !paused) { last = performance.now(); raf = requestAnimationFrame(frame); } else draw();
    pause.hidden = still.matches;
  }

  pause.addEventListener('click', () => { paused = !paused; pause.textContent = paused ? 'Play' : 'Pause'; run(); });
  still.addEventListener('change', run);
  new IntersectionObserver(([e]) => { visible = e!.isIntersecting; run(); }).observe(canvas);
  document.fonts.load('12px "JetBrains Mono"').finally(() => {
    new ResizeObserver(() => { g = layout(); draw(); }).observe(canvas);
  });
  g = layout();
}

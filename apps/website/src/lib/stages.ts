import { COLOR, ease, fit, still } from './canvas.ts';

const canvas = document.querySelector<HTMLCanvasElement>('[data-bars]');
const list = document.getElementById('stages');
if (canvas && list) {
  const data: { from: [number, number][]; to: number[] } = JSON.parse(canvas.dataset.bars!);
  // A long run is sampled so every bar stays visible. Kept lines are never dropped from the picture.
  const cap = 150;
  const step = Math.max(1, Math.ceil(data.from.length / cap));
  const rows = data.from.filter(([, k], i) => k || i % step === 0);
  const kept = rows.filter((r) => r[1]).length;
  // What a stage shows: how visible dropped lines are, how much they have folded, colour of signal, how visible the stored copy is.
  const looks = [
    { drop: 1, fold: 0, signal: 0, copy: 0 },
    { drop: 0.45, fold: 0, signal: 1, copy: 0 },
    { drop: 0, fold: 1, signal: 1, copy: 0 },
    { drop: 0, fold: 1, signal: 1, copy: 1 },
    { drop: 1, fold: 0, signal: 1, copy: 0 },
    { drop: 0, fold: 1, signal: 1, copy: 0 },
  ];
  type Look = (typeof looks)[number];
  let now: Look = { ...looks[0]! }, stage = 0, raf = 0;

  const draw = () => {
    const { c, w, h } = fit(canvas);
    const pitch = h / rows.length, bar = Math.max(1, pitch * 0.58);
    const tight = Math.min(12, h / Math.max(kept, 1) / 2.4);
    const y0 = (h - kept * tight) / 2;
    let n = 0;
    rows.forEach(([len, k], i) => {
      const full = (Math.max(len, 1.5) / 100) * w;
      if (k) {
        const a = i * pitch, b = y0 + n++ * tight;
        c.globalAlpha = 1;
        c.fillStyle = now.signal > 0.5 ? COLOR.secondary : COLOR.drop;
        c.fillRect(0, a + (b - a) * now.fold, full * (1 - 0.42 * now.copy), bar + (Math.min(7, tight * 0.6) - bar) * now.fold);
        return;
      }
      const y = i * pitch + (h / 2 - i * pitch) * now.fold;
      if (now.drop > 0.01) {
        c.globalAlpha = now.drop;
        c.fillStyle = COLOR.drop;
        c.fillRect(0, y, full * (1 - now.fold * 0.9), bar);
      }
      if (now.copy > 0.01) {
        c.globalAlpha = now.copy;
        c.fillStyle = COLOR.drop;
        c.fillRect(w * 0.66, h * 0.16 + i * pitch * 0.68, full * 0.34, Math.max(1, bar * 0.68));
      }
    });
    c.globalAlpha = 1;
  };
  const go = (to: Look) => {
    cancelAnimationFrame(raf);
    const from = { ...now }, t0 = performance.now();
    const tick = (t: number) => {
      const k = still.matches ? 1 : ease((t - t0) / 650);
      for (const key of Object.keys(from) as (keyof Look)[]) now[key] = from[key]! + (to[key]! - from[key]!) * k;
      draw();
      if (k < 1) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
  };
  const tabs = [...list.querySelectorAll('[role=tab]')];
  list.addEventListener('tab', (e) => { stage = tabs.indexOf((e as CustomEvent<HTMLElement>).detail); go(looks[stage]!); });
  new ResizeObserver(draw).observe(canvas);
}

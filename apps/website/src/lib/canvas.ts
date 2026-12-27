/** Sizes a canvas to its box at up to 2x density and returns a context in CSS pixels. */
export function fit(canvas: HTMLCanvasElement) {
  const { clientWidth: w, clientHeight: h } = canvas;
  const dpr = Math.min(devicePixelRatio || 1, 2);
  canvas.width = Math.round(w * dpr);
  canvas.height = Math.round(h * dpr);
  const c = canvas.getContext('2d')!;
  c.setTransform(dpr, 0, 0, dpr, 0, 0);
  return { c, w, h };
}
export const still = matchMedia('(prefers-reduced-motion: reduce)');
export const ease = (t: number) => (t <= 0 ? 0 : t >= 1 ? 1 : t * t * (3 - 2 * t));
export const COLOR = { line: '#1e212b', drop: '#3b4050', primary: '#8b5cf6', secondary: '#a78bfa', text: '#f5f7fa', muted: '#9399a8', success: '#34d399' };

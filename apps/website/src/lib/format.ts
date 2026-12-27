const whole = new Intl.NumberFormat('en-US');
export const int = (n: number) => whole.format(Math.round(n));
export const pct = (from: number, to: number) => (from > 0 ? (1 - to / from) * 100 : 0);
export const percent = (n: number) => {
  if (Number.isInteger(n) || Math.abs(n) >= 100) return `${n.toFixed(0)}%`;
  return `${Math.max(-99.9, Math.min(99.9, n)).toFixed(1)}%`; // 99.99% is not everything
};
export const usd = (n: number) =>
  new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', maximumFractionDigits: n >= 1000 ? 0 : 2, minimumFractionDigits: n >= 1000 ? 0 : 2 }).format(n);

export interface Price { input: number; output: number; cache_read?: number }
export interface Usage { input: number; output: number; cached: number; /** 0 to 100 */ compression: number }

const amount = (n: number) => (Number.isFinite(n) && n > 0 ? n : 0);

/** Prices are USD per million tokens. Only input-side tokens shrink; output is never changed. */
export function estimate(price: Price, usage: Usage) {
  const keep = 1 - Math.min(100, amount(usage.compression)) / 100;
  const inputSide = amount(usage.input) * price.input + amount(usage.cached) * (price.cache_read ?? price.input);
  const output = amount(usage.output) * price.output;
  const original = (inputSide + output) / 1e6;
  const optimized = (inputSide * keep + output) / 1e6;
  return {
    original,
    optimized,
    monthly: original - optimized,
    annual: (original - optimized) * 12,
    /** How much more of the same work the original budget would cover, as a fraction. */
    extraCapacity: optimized > 0 ? original / optimized - 1 : 0,
  };
}

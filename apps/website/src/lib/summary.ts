import { int, pct } from './format.ts';
import type { Result } from './types.ts';

type Facts = Omit<Result, 'text'> & { exit_code: number; origin?: string };
const count = (text: string) => text.replace(/\n$/, '').split('\n').length;

// Used at build time and in the page, so the first example does not move when its script starts.
export const note = (r: Facts) => `${r.origin === 'reproduced' ? 'reproduced output · ' : ''}exit code ${r.exit_code} · read as ${r.kind} · ${r.mode} mode`;

export function summary(r: Facts, original: string, optimized: string): string {
  if (pct(r.original_tokens, r.optimized_tokens) <= 0) return 'Nothing here was safe to remove, so the text is passed on as it was.';
  const from = count(original);
  const steps = r.steps.filter((x) => x.tokens_saved > 0).sort((a, b) => b.tokens_saved - a.tokens_saved).slice(0, 4);
  return `${int(from)} ${from === 1 ? 'line' : 'lines'} became ${int(count(optimized))}. ${steps.map((x) => `${x.technique} saved ${int(x.tokens_saved)}`).join(', ')}.`;
}

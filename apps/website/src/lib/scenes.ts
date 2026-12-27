import data from '../data/samples.json';
import { keptLines } from './lines.ts';
import type { Samples } from './types.ts';

export interface Scene { command: string; origin: string; original_tokens: number; optimized_tokens: number; lines: [text: string, kept: boolean][] }

const NOISE = 38;
const clean = (s: string) => s.replace(/\u001b\[[0-9;?]*[A-Za-z]/g, '').replace(/\t/g, '  ').split('\r').pop()!.slice(0, 90);

/** Picks the lines the hero draws, in their real order. */
export function heroScenes(): Scene[] {
  const { samples } = data as unknown as Samples;
  return ['tests', 'build', 'errors'].flatMap((id) => {
    const s = samples.find((x) => x.id === id);
    if (!s || s.optimized_tokens >= s.original_tokens) return [];
    const kept = keptLines(s.original, s.optimized);
    const all = s.original.split('\n').map((t, i): [string, boolean] => [clean(t), kept[i]!]).filter(([t]) => t.trim());
    // Around the first real failure: the dropped lines that came before it, up to 8 kept lines, the dropped lines that followed.
    const start = Math.max(0, all.findIndex(([t, k]) => k && /✕|✗|\berror\b[:[ ]|ERROR /.test(t)));
    let end = start;
    for (let n = 0; end < all.length && n < 8; end++) if (all[end]![1]) n++;
    const dropped = (part: [string, boolean][]) => part.filter(([, k]) => !k);
    const middle = all.slice(start, end).filter(([, k], i, part) => k || part.slice(Math.max(0, i - 2), i).some((l) => l[1]));
    const after = dropped(all.slice(end));
    const before = dropped(all.slice(0, start)).slice(-Math.max(NOISE - 12, NOISE - after.length));
    const lines = [...before, ...middle, ...after.slice(0, NOISE - before.length)];
    return [{ command: s.command, origin: s.origin, original_tokens: s.original_tokens, optimized_tokens: s.optimized_tokens, lines }];
  });
}

/** A line without colour codes and the space around it. */
export const bare = (line: string) => line.replace(/\u001b\[[0-9;?]*[A-Za-z]/g, '').trim();
/** A line without the repeat note the engine adds to it, such as "(×166 similar, last ...)". */
export const plain = (line: string) => bare(line).replace(/ \(×\d[^()]*\)$/, '').trim();

/** Marks which original lines survive in the optimized text: the longest common subsequence of non-empty lines. */
export function keptLines(original: string, optimized: string): boolean[] {
  const from = original.split('\n').map(bare);
  if (original === optimized) return from.map((l) => l !== '');
  const at = new Map<string, number[]>();
  optimized.split('\n').forEach((raw, i) => {
    const l = plain(raw);
    if (l) at.set(l, [i, ...(at.get(l) ?? [])]);
  });
  // Hunt and Szymanski: ends[n] is the smallest target index that finishes a common run of n + 1 lines.
  type Node = { i: number; prev?: Node };
  const ends: number[] = [];
  const runs: Node[] = [];
  from.forEach((l, i) => {
    // shortcut: a line repeated over 200 times in the result is matched only on its last 200, raise it if a picture looks wrong
    for (const j of at.get(l)?.slice(0, 200) ?? []) {
      let lo = 0, hi = ends.length;
      while (lo < hi) { const mid = (lo + hi) >> 1; if (ends[mid]! < j) lo = mid + 1; else hi = mid; }
      if (ends[lo] === j) continue; // of two equal lines, the first one is the one that was kept
      ends[lo] = j;
      runs[lo] = { i, prev: runs[lo - 1] };
    }
  });
  const kept: boolean[] = from.map(() => false);
  for (let n = runs.at(-1); n; n = n.prev) kept[n.i] = true;
  return kept;
}

/** For every kept line, the index of its line in the optimized text. -1 for the others. */
export function targets(from: string[], to: string[], kept: boolean[]): number[] {
  const goal = to.map(plain);
  let at = -1;
  return from.map((l, i) => {
    if (!kept[i]) return -1;
    const l1 = bare(l);
    do at++; while (at < goal.length && goal[at] !== l1);
    return at;
  });
}

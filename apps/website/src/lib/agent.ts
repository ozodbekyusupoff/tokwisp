// Turns benchmarks/results/agent.json (its shape is documented in benchmarks/README.md) into what the Benchmarks section shows.
import type { AgentBenchmark, Change } from './types.ts';

type Compared = { total_change_percent: number; total_ci95: [number, number]; higher: number } | null;
export interface AgentReport {
  generated: string; model: string[]; effort: string[]; claude_code: string[]; tokwisp_config: unknown; cost_label: string;
  arms: { id: string; runs: number; passed: number; regressions: number; versus_none: { cost_usd: Compared; context_tokens: Compared } | null }[];
  tasks: { task: string; category: string; arms: Record<string, Side> }[];
}
/** `cost_usd` is a mean, and null when no run was finished. */
interface Side { runs: number; passed: number; cost_usd: number | null }

const NAMES: Record<string, string> = { none: 'Claude Code alone', ponytail: 'With the ponytail plugin' };
const change = (c: Compared | undefined): Change | null => (c ? { percent: c.total_change_percent, ci95: c.total_ci95, higher: c.higher } : null);

export function agentBenchmark(r: AgentReport, mode: string): AgentBenchmark | null {
  // One single setup is compared task by task: the default mode, or the first TokWisp setup that ran.
  const main = r.arms.find((a) => a.id === `tokwisp-${mode}`) ?? r.arms.find((a) => a.id.startsWith('tokwisp'));
  if (!main || !r.arms.some((a) => a.id === 'none')) return null;
  const name = (id: string) => NAMES[id] ?? id.replace(/^tokwisp-/, 'TokWisp, ');
  return {
    date: r.generated, model: r.model.join(', '), effort: r.effort.join(', '), claude_code: r.claude_code.join(', '),
    config: r.tokwisp_config && Object.keys(r.tokwisp_config).length ? JSON.stringify(r.tokwisp_config) : null,
    cost_label: r.cost_label, runs: r.arms.reduce((n, a) => n + a.runs, 0), main: name(main.id),
    arms: r.arms.map((a) => ({ id: a.id, name: name(a.id), runs: a.runs, passed: a.passed, regressions: a.regressions, cost: change(a.versus_none?.cost_usd), context: change(a.versus_none?.context_tokens) })),
    tasks: r.tasks.flatMap((t) => {
      const without = t.arms.none, with_ = t.arms[main.id];
      const side = (s: Side) => ({ runs: s.runs, passed: s.passed, cost: s.cost_usd });
      return without && with_ ? [{ id: t.task, category: t.category, without: side(without), with: side(with_) }] : [];
    }),
  };
}

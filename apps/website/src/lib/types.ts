export interface Step { technique: string; tokens_saved: number }
export interface Result {
  text: string; kind: string; mode: string; lossy: boolean; omitted_lines: number; steps: Step[];
  original_tokens: number; optimized_tokens: number;
}
export interface Sample extends Omit<Result, 'text'> {
  id: string; label: string; command: string; exit_code: number; fixture: string;
  /** "captured" from a real run, or "reproduced" in the format of a real program. */
  origin: string;
  original: string; optimized: string;
  modes: Record<string, number>;
}
export interface Samples { engine: string | null; mode: string; samples: Sample[] }
/** Percent against the same tasks without TokWisp. Negative is less. `higher`: in how many tasks it was more. */
export interface Change { percent: number; ci95: [number, number]; higher: number }
/** Paired agent runs, made by agentBenchmark() from the harness's report. */
export interface AgentBenchmark {
  date: string; model: string; effort: string; claude_code: string; config: string | null; cost_label: string; runs: number; main: string;
  arms: { id: string; name: string; runs: number; passed: number; regressions: number; cost: Change | null; context: Change | null }[];
  tasks: { id: string; category: string; without: Side; with: Side }[];
}
interface Side { runs: number; passed: number; cost: number | null }

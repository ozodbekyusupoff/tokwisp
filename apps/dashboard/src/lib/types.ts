// Shapes of docs/CONTRACTS.md, "HTTP API (dashboard)". percent is 0..100; *_share and *_rate are 0..1.
export interface Flow { original: number; net: number }

export interface Totals extends Flow {
  optimized: number; overhead: number; percent: number; events: number; sessions: number; expansions: number;
  latency_ms_median: number; latency_ms_p95: number; exact_share: number;
  reach: { model: Flow; printed: Flow };
}
export interface UsageTotals {
  input: number; output: number; cache_read: number; cache_write: number; reasoning: number | null;
  responses: number; cache_hit_rate: number | null;
}
export interface Day extends Flow { day: string; optimized: number; saved_usd: number | null }
export interface Technique { id: string; tokens: number; events: number }
export interface ToolRow extends Flow { tool: string; events: number }
export interface ProjectRow extends Flow { id: string; percent: number; saved_usd: number | null; sessions: number }
export interface ModelRow extends Flow { model: string; provider: string; actual_usd: number | null; saved_usd: number | null }
export interface Overview {
  demo: boolean;
  totals: Totals;
  usage: UsageTotals;
  cost: {
    currency: string; actual: number | null; saved_first_pass: number | null; saved_with_rereads: number | null;
    baseline: number | null; unpriced_models: string[]; label: string;
  };
  daily: Day[]; techniques: Technique[]; tools: ToolRow[]; projects: ProjectRow[]; models: ModelRow[];
}
export interface Session extends Flow {
  id: string; agent: string; project: string; model: string | null; started: number; ended: number; live: boolean;
  percent: number; actual_usd: number | null; saved_usd: number | null; events: number;
}
export interface TokEvent {
  id: number; ts: number; session: string; project: string; agent: string; model: string | null; source: string;
  tool: string; kind: string; mode: string; reach: "model" | "printed" | null; original_tokens: number;
  optimized_tokens: number; overhead_tokens: number; method: string; latency_us: number; reference: string | null;
  techniques: Record<string, number>;
}
export interface TimelinePoint { ts: number; original: number; optimized: number; net_total: number }
export interface SessionDetail extends Omit<Session, "events"> {
  usage: UsageTotals; techniques: Technique[]; events: TokEvent[]; timeline: TimelinePoint[];
}
export interface Config {
  version: number; enabled: boolean; mode: string; extreme_opt_in: boolean; min_tokens: number; retention_days: number;
  max_store_mb: number; memory_days: number; redact: boolean; exclude: string[]; wrap: string;
  statusline: { style: string; theme: string; ascii: boolean; chain: string | null };
  dashboard_port: number; pricing_override: string | null;
}
export interface Rates {
  name?: string; aliases?: string[]; input: number; output: number; cache_read?: number | null;
  cache_write_5m?: number | null; cache_write_1h?: number | null;
}
export interface Pricing {
  version: string; currency: string;
  providers: Record<string, { name: string; source: string; verified: string; models: Record<string, Rates> }>;
}
export interface Privacy {
  home: string; db_bytes: number; references: number; reference_bytes: number; memories: number; oldest: number | null;
}

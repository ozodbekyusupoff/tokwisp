import { test } from 'node:test';
import assert from 'node:assert/strict';
import { agentBenchmark, type AgentReport } from './agent.ts';

const versus = (p: number, higher: number) => ({ total_change_percent: p, total_ci95: [p - 5, p + 5] as [number, number], higher });
const arm = (id: string, p?: number) => ({ id, runs: 2, passed: 1, regressions: 0, versus_none: p === undefined ? null : { cost_usd: versus(p, 1), context_tokens: null } });
const report: AgentReport = {
  generated: '2026-12-27', model: ['m'], effort: ['high'], claude_code: ['2.1.280'], tokwisp_config: null, cost_label: 'estimate',
  arms: [arm('none'), arm('tokwisp-safe', -1), arm('tokwisp-balanced', 12.5)],
  tasks: [
    { task: 'a', category: 'c', arms: { none: { runs: 1, passed: 1, cost_usd: 0.1 }, 'tokwisp-balanced': { runs: 1, passed: 0, cost_usd: null } } },
    { task: 'b', category: 'c', arms: { none: { runs: 1, passed: 0, cost_usd: 0.1 } } },
  ],
};

test('the default mode is compared, and a loss stays a loss', () => {
  const b = agentBenchmark(report, 'balanced')!;
  assert.equal(b.main, 'TokWisp, balanced');
  assert.equal(b.runs, 6);
  assert.deepEqual(b.arms[2]!.cost, { percent: 12.5, ci95: [7.5, 17.5], higher: 1 });
  assert.deepEqual(b.arms.map((a) => a.context), [null, null, null]);
  assert.deepEqual(b.tasks, [{ id: 'a', category: 'c', without: { runs: 1, passed: 1, cost: 0.1 }, with: { runs: 1, passed: 0, cost: null } }]);
});
test('a report without a baseline or without TokWisp shows nothing', () => {
  assert.equal(agentBenchmark({ ...report, arms: report.arms.slice(1) }, 'balanced'), null);
  assert.equal(agentBenchmark({ ...report, arms: report.arms.slice(0, 1) }, 'balanced'), null);
});

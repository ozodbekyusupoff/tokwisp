// Runs before every build. Runs the real engine (the same WebAssembly file the page uses) over recorded outputs in benchmarks/fixtures and writes src/data/samples.json and src/data/benchmarks.json.
import { access, readdir, readFile, writeFile } from 'node:fs/promises';
import { agentBenchmark } from '../src/lib/agent.ts';

const root = new URL('../../../', import.meta.url);
const target = new URL('../src/data/samples.json', import.meta.url);
const MODES = ['safe', 'balanced', 'aggressive', 'extreme'];
const MODE = 'balanced';

// Tab, label, fixture. The fixtures are described in benchmarks/fixtures.json.
const TABS = [
  ['build', 'Build logs', 'docker-build-fail'],
  ['tests', 'Test results', 'jest-fail'],
  ['diff', 'Git diff', 'git-diff'],
  ['source', 'Source code', 'source-file'],
  ['errors', 'Repeated errors', 'app-log'],
  ['json', 'JSON', 'api-list-json'],
];

const wasm = new URL('../src/wasm/tokwisp_wasm_bg.wasm', import.meta.url);
try { await access(wasm); } catch {
  console.warn('warning: src/wasm has no engine (npm run wasm), so the recorded results stay as they are');
  process.exit(0);
}
const { initSync, compress } = await import('../src/wasm/tokwisp_wasm.js');
initSync({ module: await readFile(wasm) });
const manifest = JSON.parse(await readFile(new URL('benchmarks/fixtures.json', root), 'utf8'));
const samples = [];
for (const [id, label, name] of TABS) {
  const spec = manifest.find((f) => f.id === name);
  if (!spec) throw new Error(`benchmarks/fixtures.json has no fixture "${name}"`);
  const { command, exit_code } = spec;
  const original = await readFile(new URL(`benchmarks/${spec.file}`, root), 'utf8');
  const run = (mode) => JSON.parse(compress(original, command, exit_code, mode));
  const { text, ...result } = run(MODE);
  samples.push({ id, label, command, exit_code, fixture: name, origin: spec.origin, original, optimized: text, ...result, modes: Object.fromEntries(MODES.map((m) => [m, run(m).optimized_tokens])) });
  console.log(id.padEnd(8), name.padEnd(20), result.kind.padEnd(10), result.original_tokens, '->', result.optimized_tokens);
}
const version = (await readFile(new URL('Cargo.toml', root), 'utf8')).match(/^version = "(.+)"/m)[1];
await writeFile(target, JSON.stringify({ engine: version, mode: MODE, samples }, null, 1) + '\n');

// The offline benchmark: the file the harness published if there is one, otherwise the same engine over every recorded output.
// The agent part comes from the harness's own report and nowhere else. Without it the page says "pending".
const dir = new URL('benchmarks/results/', root);
const results = [];
for (const name of (await readdir(dir).catch(() => [])).filter((n) => n.endsWith('.json')).sort()) results.push(JSON.parse(await readFile(new URL(name, dir), 'utf8')));
const published = results.findLast((r) => r.fixtures && r.summary && r.tokenizer);
const offline = { mode: MODE, tokenizer: published?.tokenizer ?? 'estimate', kept: 0, missing: 0, captured: 0, reproduced: 0, fixtures: [] };
for (const f of manifest) offline[f.origin]++;
if (published) {
  for (const f of published.fixtures) {
    const r = f.results.find((x) => x.mode === MODE);
    offline.kept += r.must_keep_total - r.must_keep_missing.length;
    offline.missing += r.must_keep_missing.length;
    offline.fixtures.push({ id: f.name, kind: f.kind, original: r.original, optimized: r.optimized });
  }
} else {
  const bare = (s) => s.replace(/\u001b\[[0-9;?]*[A-Za-z]/g, '');
  for (const f of manifest) {
    const r = JSON.parse(compress(await readFile(new URL(`benchmarks/${f.file}`, root), 'utf8'), f.command, f.exit_code, MODE));
    const text = bare(r.text);
    for (const must of f.must_keep) {
      if (text.includes(must)) offline.kept++;
      else { offline.missing++; console.warn(`lost in ${f.id}: ${must}`); }
    }
    offline.fixtures.push({ id: f.id, kind: r.kind, original: r.original_tokens, optimized: r.optimized_tokens });
  }
}
const benchmarks = new URL('../src/data/benchmarks.json', import.meta.url);
const report = await readFile(new URL('agent.json', dir), 'utf8').catch((e) => { if (e.code !== 'ENOENT') throw e; });
const agent = report ? agentBenchmark(JSON.parse(report), MODE) : null;
await writeFile(benchmarks, JSON.stringify({ agent, offline }, null, 1) + '\n');
console.log(`offline: ${offline.fixtures.length} outputs, ${offline.kept} must-keep strings kept, ${offline.missing} lost. Agent results: ${agent ? 'yes' : 'pending'}`);

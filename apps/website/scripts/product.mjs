// Captures real output of the installed command for the Features section.
// Usage: node scripts/product.mjs <path to the tokwisp binary>
import { execFileSync } from 'node:child_process';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const bin = process.argv[2] && resolve(process.argv[2]);
if (!bin) { console.error('usage: node scripts/product.mjs <path to the tokwisp binary>'); process.exit(2); }
const root = fileURLToPath(new URL('../../../', import.meta.url));
const data = new URL('../src/data/', import.meta.url);
const home = await mkdtemp(join(tmpdir(), 'tokwisp-site-'));
const tw = (...args) => execFileSync(bin, args, { cwd: root, encoding: 'utf8', env: { ...process.env, TOKWISP_HOME: home, NO_COLOR: '1' }, stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 1 << 28 }).trimEnd();

try {
  const { initSync, compress } = await import('../src/wasm/tokwisp_wasm.js');
  initSync({ module: await readFile(new URL('../src/wasm/tokwisp_wasm_bg.wasm', import.meta.url)) });
  const tokens = (text) => JSON.parse(compress(text, '', 0, 'safe')).original_tokens.toLocaleString('en-US');

  const printed = tw('run', '--', 'cat', 'benchmarks/fixtures/app-log.txt');
  const ref = printed.match(/ expand (tw_\w+)/)[1];
  const expand = ['expand', ref, '--grep', 'ERROR'];
  const expanded = tw(...expand);
  const file = 'crates/compress/src/signal.rs';
  const outline = tw('outline', file);
  for (const f of ['git-log', 'jest-fail', 'docker-build', 'source-file']) tw('run', '--', 'cat', `benchmarks/fixtures/${f}.txt`);
  const stats = tw('stats', '--all');
  await writeFile(new URL('product.json', data), JSON.stringify([
    { title: 'Nothing is gone for good.', text: 'Every shortened text ends with a reference to the full one. The agent can open all of it, some lines, or only what matches a search.', command: `tw ${expand.join(' ')}`, output: expanded },
    { title: 'Read the map, not the file.', text: `Agents often open a whole file to find one function. The outline of this one takes ${tokens(outline)} tokens. The file takes ${tokens(await readFile(join(root, file), 'utf8'))}.`, command: `tw outline ${file}`, output: outline },
    { title: 'It counts its own cost.', text: 'Marker lines and expansions are subtracted from the result. This is the report after printing five of our recorded outputs, so it shows the format, not a typical saving.', command: 'tw stats --all', output: stats },
  ], null, 1) + '\n');
} finally {
  await rm(home, { recursive: true, force: true });
}

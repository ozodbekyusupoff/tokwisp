// Real downloads from a local server with a fake release; HOME is a temporary folder.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

const launcher = fileURLToPath(new URL("../bin/tokwisp.js", import.meta.url));
const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
const targets = { "darwin-arm64": "aarch64-apple-darwin", "darwin-x64": "x86_64-apple-darwin", "linux-x64": "x86_64-unknown-linux-musl", "linux-arm64": "aarch64-unknown-linux-musl" };
const asset = `tokwisp-${version}-${targets[`${process.platform}-${process.arch}`]}.tar.gz`;
const options = { skip: process.platform === "win32" && "the fake program is a shell script" };
const files = new Map();
let requests = 0;
let base;
const server = createServer((request, response) => {
  requests++;
  const body = files.get(request.url);
  response.writeHead(body ? 200 : 404).end(body);
});
before(async () => {
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  base = `http://127.0.0.1:${server.address().port}/releases`;
});
after(() => server.close());

const script = (says) => `#!/bin/sh\ncase "$1" in --version) echo "tokwisp ${says}";; fail) exit 7;; wait) trap 'exit 9' TERM; echo ready; while :; do sleep 0.05; done;; *) printf '%s|' "$@"; cat;; esac\n`;

function release(says, tamper = false) {
  const dir = mkdtempSync(join(tmpdir(), "tokwisp-release-"));
  writeFileSync(join(dir, "tokwisp"), script(says));
  chmodSync(join(dir, "tokwisp"), 0o755);
  execFileSync("tar", ["-czf", asset, "tokwisp"], { cwd: dir });
  const archive = readFileSync(join(dir, asset));
  files.set(`/releases/download/v${version}/${asset}`, archive);
  files.set(`/releases/download/v${version}/SHA256SUMS`, `${"0".repeat(64)}  other.zip\n${createHash("sha256").update(tamper ? "x" : archive).digest("hex")}  ${asset}\n`);
}
function start(home, args, { input = "", onLine, env = {} } = {}) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, [launcher, ...args], { env: { PATH: process.env.PATH, HOME: home, TOKWISP_BASE_URL: base, ...env } });
    let out = "", err = "";
    child.stdout.on("data", (part) => { out += part; onLine?.(child); });
    child.stderr.on("data", (part) => (err += part));
    child.on("close", (code) => resolve({ code, out, err }));
    child.stdin.end(input);
  });
}
const empty = () => mkdtempSync(join(tmpdir(), "tokwisp-home-"));

test("downloads once, passes arguments, input and the exit code", options, async () => {
  release(version);
  const home = empty();
  const first = await start(home, ["init", "a b"], { input: "in" });
  assert.deepEqual([first.code, first.out], [0, "init|a b|in"], first.err);
  assert.match(first.err, /installed .*add .* to your PATH/s);
  assert.deepEqual(readdirSync(join(home, ".tokwisp/bin")).sort(), ["tokwisp", "tw"]);
  assert.equal(execFileSync(join(home, ".tokwisp/bin/tw"), ["--version"], { encoding: "utf8" }).trim(), `tokwisp ${version}`);
  const before = requests;
  const second = await start(home, ["fail"]);
  assert.deepEqual([second.code, second.err, requests], [7, "", before]);
});

test("forwards SIGTERM to the program", options, async () => {
  release(version);
  const result = await start(empty(), ["wait"], { onLine: (child) => child.kill("SIGTERM") });
  assert.deepEqual([result.code, result.out], [9, "ready\n"]);
});

test("a wrong checksum, a program that does not start and a missing release install nothing", options, async () => {
  const cases = [
    [() => release(version, true), /does not match its checksum/],
    [() => release("9"), /does not start/],
    [() => files.clear(), /HTTP 404/],
  ];
  for (const [prepare, message] of cases) {
    prepare();
    const home = empty();
    const result = await start(home, ["status"]);
    assert.equal(result.code, 1);
    assert.match(result.err, message);
    assert.deepEqual(existsSync(join(home, ".tokwisp/bin")) ? readdirSync(join(home, ".tokwisp/bin")) : [], []);
  }
});

test("keeps a newer program, replaces an older one, and does not start itself", options, async () => {
  release(version);
  const place = (home, text) => {
    const dir = join(home, ".local/bin");
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "tokwisp"), text);
    chmodSync(join(dir, "tokwisp"), 0o755);
  };
  for (const [text, downloads] of [[script("99.0.0"), 0], [script("0.0.1"), 2], [`#!/bin/sh\nexec "${process.execPath}" "${launcher}" "$@"\n`, 2]]) {
    const home = empty();
    place(home, text);
    const before = requests;
    const result = await start(home, ["status"]);
    assert.deepEqual([result.code, result.out, requests - before], [0, "status|", downloads], result.err);
  }
});

test("a hook never downloads: it uses an older program or stays silent", options, async () => {
  release(version);
  const home = empty();
  const before = requests;
  assert.deepEqual(await start(home, ["hook", "claude-code", "pre-tool-use"], { input: "{}" }), { code: 0, out: "", err: "" });
  assert.deepEqual(await start(home, ["hook", "cursor", "pre-tool-use"], { input: "{}" }), { code: 0, out: "{}\n", err: "" });
  mkdirSync(join(home, ".tokwisp/bin"), { recursive: true });
  writeFileSync(join(home, ".tokwisp/bin/tokwisp"), script("0.0.1"), { mode: 0o755 });
  const old = await start(home, ["hook", "codex", "stop"], { input: "{}" });
  assert.deepEqual([old, requests], [{ code: 0, out: "hook|codex|stop|{}", err: "" }, before]);
});

test("TOKWISP_BIN that names this launcher does not start it for ever", options, async () => {
  release(version);
  const wrapper = join(empty(), "tokwisp");
  writeFileSync(wrapper, `#!/bin/sh\nDEPTH=x$DEPTH; export DEPTH; [ "$DEPTH" != xxxx ] || exit 99\nexec "${process.execPath}" "${launcher}" "$@"\n`, { mode: 0o755 });
  const result = await start(empty(), ["status"], { env: { TOKWISP_BIN: wrapper } });
  assert.deepEqual([result.code, result.out], [0, "status|"], result.err);
});

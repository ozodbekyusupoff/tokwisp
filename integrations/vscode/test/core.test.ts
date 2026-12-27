import assert from "node:assert/strict";
import { chmodSync, mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import { count, findBinary, findReference, parseCompressed, parseToday, run } from "../src/core.ts";

const home = mkdtempSync(join(tmpdir(), "tokwisp-vscode-"));
const exe = process.platform === "win32" ? "tokwisp.exe" : "tokwisp";
const place = (...parts: string[]) => {
  const dir = join(home, ...parts);
  mkdirSync(dir, { recursive: true });
  const path = join(dir, exe);
  writeFileSync(path, "#!/bin/sh\ncat; exit 0\n");
  chmodSync(path, 0o755);
  return path;
};

test("finds the binary in order and never falls back from a wrong setting", () => {
  assert.equal(findBinary("", { PATH: "/nowhere" }, home), undefined);
  const own = place(".tokwisp", "bin");
  assert.equal(findBinary("", { PATH: "/nowhere" }, home), own);
  const local = place(".local", "bin");
  assert.equal(findBinary("", {}, home), local);
  const path = place("onpath");
  assert.equal(findBinary("", { PATH: ["relative", join(home, "onpath")].join(delimiter) }, home), path);
  assert.equal(findBinary("", { TOKWISP_BIN: own, PATH: join(home, "onpath") }, home), own);
  assert.equal(findBinary(own, {}, home), own);
  assert.equal(findBinary(join(home, "missing"), {}, home), undefined);
  assert.equal(findBinary("tokwisp", { PATH: join(home, "onpath") }, home), undefined);
});

test("runs a program with input and reports its error text", { skip: process.platform === "win32" }, async () => {
  assert.equal(await run(place("cat"), [], "a\nb"), "a\nb");
  await assert.rejects(run("/bin/sh", ["-c", "echo broken >&2; exit 3"]), /broken/);
});

test("checks what the CLI printed", () => {
  assert.deepEqual(parseToday('{"totals":{"net":-5,"percent":-1.5,"events":2,"other":1}}'), { net: -5, percent: -1.5, events: 2 });
  assert.throws(() => parseToday('{"totals":{}}'));
  assert.throws(() => parseCompressed('{"text":1}'));
});

test("formats counts and finds references", () => {
  assert.equal(count(12_345), "12.3K");
  assert.equal(count(-40), "-40");
  assert.equal(findReference("[TokWisp: 3 of 9 lines left out · full text: tw expand tw_7k2m9qx4ab]"), "tw_7k2m9qx4ab");
  assert.equal(findReference("tw_; rm -rf /"), undefined);
});

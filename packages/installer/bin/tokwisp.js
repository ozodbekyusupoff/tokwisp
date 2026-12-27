#!/usr/bin/env node
// Starts the native tokwisp program. Downloads it once from the GitHub release, checks its SHA-256, keeps it in ~/.tokwisp/bin.
"use strict";
const { spawn, spawnSync } = require("node:child_process");
const { createHash } = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const { version } = require("../package.json");
const RELEASES = "https://github.com/ozodbekyusupoff/tokwisp/releases";
const TARGETS = {
  "darwin-arm64": "aarch64-apple-darwin",
  "darwin-x64": "x86_64-apple-darwin",
  "linux-x64": "x86_64-unknown-linux-musl",
  "linux-arm64": "aarch64-unknown-linux-musl",
  "win32-x64": "x86_64-pc-windows-gnu",
  "win32-arm64": "x86_64-pc-windows-gnu", // Windows on Arm runs x64 programs
};
const windows = process.platform === "win32";
const PROBE = "TOKWISP_LAUNCHER_PROBE";
const exe = windows ? ".exe" : "";
const bin = path.join(os.homedir(), ".tokwisp", "bin");
const own = path.join(bin, `tokwisp${exe}`);

function fail(message) {
  console.error(`tokwisp: ${message}`);
  process.exit(1);
}

/** True for a native program of this version or newer: `tokwisp update` may be ahead of this package. */
function usable(file, anyVersion = false) {
  const found = /(\d+)\.(\d+)\.(\d+)/.exec(spawnSync(file, ["--version"], { encoding: "utf8", timeout: 10_000, windowsHide: true, env: { ...process.env, [PROBE]: "1" } }).stdout ?? "");
  if (!found || anyVersion) return Boolean(found);
  const wanted = version.split(".").map(Number);
  const different = wanted.findIndex((part, i) => part !== Number(found[i + 1]));
  return different < 0 || Number(found[different + 1]) > wanted[different];
}

async function get(url) {
  const reply = await fetch(url, { signal: AbortSignal.timeout(300_000) });
  if (!reply.ok) throw new Error(`${url}: HTTP ${reply.status}`);
  return Buffer.from(await reply.arrayBuffer());
}

function put(from, to) {
  try {
    fs.renameSync(from, to);
  } catch (error) {
    if (!windows) throw error;
    // Windows does not replace a running program, but lets it be renamed.
    fs.renameSync(to, `${to}.old-${process.pid}`);
    fs.renameSync(from, to);
  }
}

async function download() {
  const target = TARGETS[`${process.platform}-${process.arch}`];
  if (!target) throw new Error(`there is no build for ${process.platform} ${process.arch}; build it with: cargo install --git https://github.com/ozodbekyusupoff/tokwisp tokwisp`);
  const base = (process.env.TOKWISP_BASE_URL || RELEASES).replace(/\/+$/, "");
  if (!/^https:\/\/|^http:\/\/(127\.0\.0\.1|localhost):/.test(base)) throw new Error("TOKWISP_BASE_URL must start with https://");
  const asset = `tokwisp-${version}-${target}.${windows ? "zip" : "tar.gz"}`;
  console.error(`tokwisp: downloading ${asset}`);
  const [sums, archive] = await Promise.all([get(`${base}/download/v${version}/SHA256SUMS`), get(`${base}/download/v${version}/${asset}`)]);
  const line = sums.toString().split(/\r?\n/).find((entry) => entry.split(/\s+\*?/)[1] === asset);
  if (!line) throw new Error(`SHA256SUMS does not list ${asset}`);
  if (line.split(/\s/)[0].toLowerCase() !== createHash("sha256").update(archive).digest("hex")) throw new Error(`${asset} does not match its checksum; nothing was installed`);

  fs.mkdirSync(bin, { recursive: true });
  const work = fs.mkdtempSync(path.join(bin, ".download-"));
  try {
    fs.writeFileSync(path.join(work, asset), archive);
    // Windows ships bsdtar, which reads zip; a GNU tar earlier on PATH does not.
    const tar = windows ? path.join(process.env.SystemRoot || "C:\\Windows", "System32", "tar.exe") : "tar";
    const { status, error, stderr } = spawnSync(tar, ["-xf", asset], { cwd: work, encoding: "utf8", windowsHide: true });
    if (error || status) throw new Error(`could not unpack ${asset}: ${error ? error.message : stderr.trim()}`);
    const fresh = path.join(work, `tokwisp${exe}`);
    fs.chmodSync(fresh, 0o755);
    if (!usable(fresh)) throw new Error("the downloaded program does not start on this system; nothing was installed");
    const short = path.join(work, `tw${exe}`);
    if (windows) fs.copyFileSync(fresh, short);
    else fs.symlinkSync("tokwisp", short);
    put(fresh, own);
    put(short, path.join(bin, `tw${exe}`));
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
  const onPath = (process.env.PATH || "").split(path.delimiter).some((dir) => path.resolve(dir) === bin);
  console.error(`tokwisp: installed ${own}${onPath ? "" : `\ntokwisp: add ${bin} to your PATH to use "tokwisp" and "tw" directly`}`);
}

async function main() {
  if (process.env[PROBE]) process.exit(1); // a package manager put this launcher where the program is expected: do not loop
  let program = process.env.TOKWISP_BIN;
  delete process.env.TOKWISP_BIN; // it may name this launcher: the next one must not follow it again
  const hook = process.argv[2] === "hook";
  if (!program) program = [own, path.join(os.homedir(), ".local", "bin", `tokwisp${exe}`)].find((file) => usable(file, hook));
  if (!program && hook) {
    // An agent waits for its hooks: never download there. Cursor and Copilot want an object, the others silence.
    if (["cursor", "copilot"].includes(process.argv[3])) console.log("{}");
    return;
  }
  if (!program) {
    await download();
    program = own;
  }
  // Asynchronous, so that signals reach the program: it may be a long-running MCP server.
  const child = spawn(program, process.argv.slice(2), { stdio: "inherit" });
  child.on("error", (error) => fail(error.message));
  for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(signal, () => child.kill(signal));
  child.on("exit", (code, signal) => process.exit(signal ? 128 + (os.constants.signals[signal] || 1) : code));
}

main().catch((error) => fail(error.message + (error.cause ? ` (${error.cause.message})` : "")));

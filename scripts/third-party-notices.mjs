#!/usr/bin/env node
// Writes THIRD_PARTY_NOTICES.md: the licence texts of everything that is inside the released programs, the dashboard and the website.
// `--check` only compares. Both fail on a licence that is not in the list below, so a new dependency cannot bring in another one unnoticed.
// Needs cargo, and `npm ci` in apps/dashboard and apps/website.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const targets = ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "x86_64-pc-windows-gnu"];
const accepted = new Set(["MIT", "MIT-0", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "Unlicense", "CC0-1.0", "Unicode-3.0", "CDLA-Permissive-2.0", "OFL-1.1"]);
// zstd may be used under BSD or GPLv2. It is used under BSD, so the GPL text does not apply.
const notChosen = (id, file) => id.startsWith("zstd-sys ") && file.endsWith("COPYING");

const cargo = (...args) => execFileSync("cargo", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "inherit"] });
const json = (path) => JSON.parse(readFileSync(join(root, path), "utf8"));

/** Whether an SPDX expression can be met with the given licences only. "/" is the old spelling of OR. */
export function satisfied(expression, licences) {
  const tokens = (expression ?? "").replaceAll("/", " OR ").match(/[()]|[\w.+-]+(?: WITH [\w.+-]+)?/g) ?? [];
  const term = () => {
    if (tokens[0] !== "(") return licences.has(tokens.shift());
    tokens.shift();
    const value = or();
    if (tokens.shift() !== ")") throw new Error(`cannot read the licence "${expression}"`);
    return value;
  };
  const and = () => { let value = term(); while (tokens[0] === "AND") { tokens.shift(); value = term() && value; } return value; };
  const or = () => { let value = and(); while (tokens[0] === "OR") { tokens.shift(); value = and() || value; } return value; };
  const value = or();
  if (tokens.length) throw new Error(`cannot read the licence "${expression}"`);
  return value;
}

const mit = (copyright) => `MIT License

${copyright}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.`;

// Parts that no package manager lists.
const zpl = `Copyright (c) 2009 - 2013 by the mingw-w64 project

This license has been certified as open source. It has also been designated
as GPL compatible by the Free Software Foundation (FSF).

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

   1. Redistributions in source code must retain the accompanying copyright
      notice, this list of conditions, and the following disclaimer.
   2. Redistributions in binary form must reproduce the accompanying
      copyright notice, this list of conditions, and the following disclaimer
      in the documentation and/or other materials provided with the
      distribution.
   3. Names of the copyright holders must not be used to endorse or promote
      products derived from this software without prior written permission
      from the copyright holders.
   4. The right to distribute this software or to use it for any purpose does
      not give you the right to use Servicemarks (sm) or Trademarks (tm) of
      the copyright holders.  Use of them is covered by separate agreement
      with the copyright holders.
   5. If any files are modified, you must cause the modified files to carry
      prominent notices stating that you changed the files and the date of
      any change.

Disclaimer

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS \`\`AS IS'' AND ANY EXPRESSED
OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO
EVENT SHALL THE COPYRIGHT HOLDERS BE LIABLE FOR ANY DIRECT, INDIRECT,
INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA,
OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE,
EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`;
const others = [
  ["Rust standard library", "MIT OR Apache-2.0", "all programs", "https://github.com/rust-lang/rust", mit("Copyright (c) The Rust Project Contributors")],
  ["musl libc", "MIT", "Linux programs", "https://musl.libc.org", mit("Copyright © 2005-2020 Rich Felker, et al.")],
  ["Zig compiler runtime", "MIT", "Linux and Windows programs", "https://ziglang.org", mit("Copyright (c) Zig contributors")],
  ["mingw-w64 runtime", "ZPL-2.1", "Windows program", "https://www.mingw-w64.org", zpl],
  ["tiktoken (code in tiktoken-rs, vocabularies)", "MIT", "all programs", "https://github.com/openai/tiktoken", mit("Copyright (c) 2022 OpenAI, Shantanu Jain")],
  ["SQLite (in libsqlite3-sys)", "public domain", "all programs", "https://sqlite.org/copyright.html", null],
];

function licenceFiles(id, dir, expression) {
  const found = readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile() && /^(licen[cs]e|copying|copyright|notice|unlicen[cs]e)/i.test(e.name))
    .map((e) => join(e.parentPath, e.name)).filter((file) => !/[\\/]node_modules[\\/]/.test(file.slice(dir.length)) && !notChosen(id, file)).sort();
  // Where MIT alone is enough, MIT is the choice. Files in subfolders belong to other people's code and always stay.
  const chosen = satisfied(expression, new Set(["MIT"])) ? found.filter((file) => dirname(file) === dir && /mit/i.test(basename(file))) : [];
  return chosen.length ? [...chosen, ...found.filter((file) => dirname(file) !== dir)] : found;
}

function collect() {
  const packages = new Map(JSON.parse(cargo("metadata", "--format-version", "1", "--locked")).packages.map((p) => [`${p.name} ${p.version}`, p]));
  const parts = new Map(); // "name version" -> { licence, url, where, texts }
  const add = (id, where, licence, url, dir, authors) => {
    if (parts.has(id)) return void parts.get(id).where.add(where);
    if (!satisfied(licence, accepted)) throw new Error(`${id}: the licence "${licence}" is not in the accepted list`);
    let texts = licenceFiles(id, dir, licence).map((file) => readFileSync(file, "utf8"));
    if (!texts.length) {
      if (!satisfied(licence, new Set(["MIT"]))) throw new Error(`${id}: no licence file, and the text of "${licence}" is not known here`);
      texts = [mit(`Copyright (c) the authors of ${id.split(" ")[0]}: ${authors.map((a) => a.replace(/ <.*>/, "")).join(", ")}\n(The package has no licence file. This is the standard text of the licence it names.)`)];
    }
    parts.set(id, { licence, url, where: new Set([where]), texts });
  };
  const crates = (crate, target, where) => {
    for (const line of cargo("tree", "-p", crate, "--target", target, "-e", "normal,no-proc-macro", "--locked", "--prefix", "none", "-f", "{p}").split("\n")) {
      const [, name, version] = /^(\S+) v(\S+)/.exec(line) ?? [];
      const p = packages.get(`${name} ${version}`);
      if (p?.source) add(`${name} ${version}`, where, p.license, p.repository ?? `https://crates.io/crates/${name}`, dirname(p.manifest_path), p.authors);
    }
  };
  for (const target of targets) crates("tokwisp", target, target);
  crates("tokwisp-wasm", "wasm32-unknown-unknown", "website");

  const npm = (app, where, names) => {
    for (const name of names) {
      const dir = join(root, app, "node_modules", name);
      if (!existsSync(dir)) throw new Error(`${dir} is missing; run npm ci in ${app}`);
      const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
      add(`${p.name} ${p.version}`, where, p.license, `https://www.npmjs.com/package/${p.name}`, dir, []);
      npm(app, where, Object.keys(p.dependencies ?? {}));
    }
  };
  // Tailwind and the website's fonts are development dependencies whose output is what gets shipped.
  npm("apps/dashboard", "dashboard", [...Object.keys(json("apps/dashboard/package.json").dependencies), "tailwindcss"]);
  npm("apps/website", "website", ["tailwindcss", ...Object.keys(json("apps/website/package.json").devDependencies).filter((name) => name.startsWith("@fontsource"))]);
  for (const path of ["integrations/vscode", "integrations/opencode", "packages/installer"])
    if (json(`${path}/package.json`).dependencies) throw new Error(`${path} has dependencies now: add them here`);
  return parts;
}

function render(parts) {
  const where = (set) => (targets.every((t) => set.has(t)) ? ["all programs", ...[...set].filter((w) => !targets.includes(w))] : [...set]).join(", ");
  const sorted = [...parts].sort(([a], [b]) => (a < b ? -1 : 1));
  const rows = sorted.map(([id, p]) => [id, p.licence.replaceAll("/", " OR "), where(p.where), p.url]);
  const groups = new Map(); // text without its line breaks -> { text, users }
  const use = (id, raw) => {
    const text = raw.replace(/\r\n?/g, "\n").split("\n").map((line) => line.trimEnd()).join("\n").replace(/^\n+|\n+$/g, "");
    const key = text.replace(/\s+/g, " ").trim();
    groups.set(key, { text: groups.get(key)?.text ?? text, users: (groups.get(key)?.users ?? new Set()).add(id) });
  };
  for (const [name, licence, places, url, text] of others) {
    rows.push([name, licence, places, url]);
    if (text) use(name, text);
  }
  for (const [id, p] of sorted) for (const text of p.texts) use(id, text);
  const table = (list) => ["| Part | Licence | Contained in | Source |", "|---|---|---|---|", ...list.map((row) => `| ${row.join(" | ")} |`)].join("\n");
  const fence = (text) => "`".repeat(Math.max(3, ...(text.match(/`+/g) ?? []).map((run) => run.length + 1)));
  return `# Third-party notices

TokWisp is under the MIT licence (see LICENSE). Its programs, the dashboard inside them and the website contain the parts below, each under its own licence. The VS Code extension, the OpenCode plugin and the npm installer contain no third-party packages.

Where a part offers a choice of licences that includes MIT, it is used under MIT. zstd and the Jitter Entropy library in AWS-LC offer BSD or GPLv2 and are used under BSD.

Made by \`node scripts/third-party-notices.mjs\`. Do not edit by hand.

## Parts

${table(rows)}

## Licence texts

${[...groups.values()].map(({ text, users }) => `### ${[...users].join(", ")}\n\n${fence(text)}text\n${text}\n${fence(text)}`).join("\n\n")}
`;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  // A self-check of the only part with branches.
  const only = new Set(["MIT", "ISC"]);
  for (const [expression, want] of [["MIT/Apache-2.0", true], ["GPL-3.0 AND MIT", false], ["(MIT OR GPL-3.0) AND ISC", true], ["GPL-3.0 OR MIT AND Zlib", false], ["", false]])
    if (satisfied(expression, only) !== want) throw new Error(`self-check failed: ${expression}`);
  const file = join(root, "THIRD_PARTY_NOTICES.md");
  const parts = collect(), text = render(parts);
  if (!process.argv.includes("--check")) writeFileSync(file, text);
  else if (!existsSync(file) || readFileSync(file, "utf8") !== text) {
    console.error("THIRD_PARTY_NOTICES.md is out of date; run node scripts/third-party-notices.mjs");
    process.exit(1);
  }
  console.log(`${parts.size} packages, every licence accepted`);
}

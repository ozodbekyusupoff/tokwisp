// The rules of agentskills.io/specification that apply here, and a size budget.
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

const root = new URL("../../skills/tokwisp/", import.meta.url);
const text = readFileSync(new URL("SKILL.md", root), "utf8").replaceAll("\r\n", "\n");

test("SKILL.md follows the specification", () => {
  const [, front, body] = /^---\n(.*?)\n---\n(.*)$/s.exec(text);
  const fields = Object.fromEntries([...front.matchAll(/^([\w-]+): ?(.*)$/gm)].map((match) => [match[1], match[2]]));
  const known = ["name", "description", "license", "compatibility", "metadata", "allowed-tools"];
  assert.deepEqual(Object.keys(fields).filter((key) => !known.includes(key)), []);
  assert.equal(fields.name, "tokwisp"); // must equal the folder name
  assert.ok(!fields.description.includes(": "), "an unquoted colon breaks the YAML");
  // Budget: 60 and 450 tokens. Measured with o200k_base: 40 and 419, about 4.1 characters per token.
  assert.ok(fields.description.length <= 240, `description has ${fields.description.length} characters`);
  assert.ok(body.length <= 1850, `body has ${body.length} characters`);
});

test("every reference exists, is linked, and links are one level deep", () => {
  const links = [...text.matchAll(/\]\((references\/[\w-]+\.md)\)/g)].map((match) => match[1]);
  for (const link of links) assert.ok(existsSync(new URL(link, root)), link);
  assert.deepEqual(readdirSync(new URL("references/", root)).map((name) => `references/${name}`).sort(), links.sort());
});

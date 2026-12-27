// Adds the installers next to the pages and refuses a build the strict CSP would break.
import { copyFile, glob, readFile } from 'node:fs/promises';

const dist = new URL('../dist/', import.meta.url);
for (const name of ['install.sh', 'install.ps1']) {
  try {
    await copyFile(new URL(`../../../scripts/${name}`, import.meta.url), new URL(name, dist));
  } catch (e) {
    if (e.code !== 'ENOENT') throw e;
    console.warn(`warning: scripts/${name} does not exist yet, so ${name} is not part of this build`);
  }
}
// The site hands out fonts and the wasm engine: their licences must travel with them.
await copyFile(new URL('../../../THIRD_PARTY_NOTICES.md', import.meta.url), new URL('third-party-notices.txt', dist));
const bad = [];
for await (const file of glob('**/*.html', { cwd: dist })) {
  const html = await readFile(new URL(file, dist), 'utf8');
  for (const [tag] of html.matchAll(/<script\b(?![^>]*\bsrc=)(?![^>]*ld\+json)[^>]*>|<style\b[^>]*>|<[a-z][^>]*\sstyle="[^"]*"/g)) bad.push(`${file}: ${tag.slice(0, 120)}`);
}
if (bad.length) { console.error(`Blocked by the site's CSP:\n${bad.join('\n')}`); process.exit(1); }

import { getCollection } from 'astro:content';
import { AUTHOR, INSTALL, REPO, SITE } from '../lib/site.ts';

export async function GET() {
  const guides = (await getCollection('guide')).sort((a, b) => a.data.order - b.data.order);
  return new Response(`# TokWisp

> A local-first token optimizer for AI coding agents. It shortens tool output before it enters the agent's context, keeps errors intact, stores every original locally, and measures the result. Free and open source under MIT. No paid plan, no account.

- Command line: \`tokwisp\`, short form \`tw\`
- Install on macOS or Linux: \`${INSTALL.unix}\`
- Install on Windows: \`${INSTALL.windows}\`
- Install with npm: \`${INSTALL.npm}\`
- Get an original back: \`tw expand <reference>\`
- Remove it: \`tokwisp uninstall\`
- Dollar figures are API-equivalent estimates, not savings on a subscription
- Author: ${AUTHOR.name}, ${AUTHOR.url}

## Docs

${guides.map((g) => `- [${g.data.title}](${SITE}/docs/${g.id}): ${g.data.description}`).join('\n') || `- [Documentation](${SITE}/docs)`}

## Source

- [Repository](${REPO})
- [Releases](${REPO}/releases)
`, { headers: { 'content-type': 'text/plain; charset=utf-8' } });
}

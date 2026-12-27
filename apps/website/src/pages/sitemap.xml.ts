import { getCollection } from 'astro:content';
import { SITE } from '../lib/site.ts';

export async function GET() {
  const paths = ['/', '/docs', ...(await getCollection('guide')).map((e) => `/docs/${e.id}`)];
  const body = paths.map((p) => `<url><loc>${SITE}${p}</loc></url>`).join('');
  return new Response(`<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">${body}</urlset>\n`, { headers: { 'content-type': 'application/xml' } });
}

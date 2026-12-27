// Serves dist with the same clean URLs, headers and compression as Firebase Hosting, so the CSP is tested locally.
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, matchesGlob, normalize } from 'node:path';
import { fileURLToPath } from 'node:url';
import { brotliCompressSync, constants } from 'node:zlib';

const { hosting } = JSON.parse(await readFile(new URL('../../../firebase.json', import.meta.url), 'utf8'));
const dist = fileURLToPath(new URL('../dist', import.meta.url));
const port = Number(process.env.PORT ?? 4321);
const TYPES = { '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.js': 'text/javascript', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png', '.ico': 'image/x-icon', '.woff2': 'font/woff2', '.wasm': 'application/wasm', '.txt': 'text/plain; charset=utf-8', '.xml': 'application/xml' };

createServer(async (req, res) => {
  const path = normalize(decodeURIComponent(new URL(req.url, 'http://x').pathname));
  let status = 200, file = path === '/' ? '/index.html' : path;
  let body = await readFile(dist + file).catch(() => readFile(dist + (file = `${path}.html`))).catch(() => null);
  if (!body) { status = 404; body = await readFile(dist + (file = '/404.html')); }
  res.setHeader('Content-Type', TYPES[extname(file)] ?? 'application/octet-stream');
  for (const rule of hosting.headers) {
    if (!matchesGlob(path, rule.source.startsWith('/') ? rule.source : `/${rule.source}`) && rule.source !== '**') continue;
    for (const { key, value } of rule.headers) res.setHeader(key, value.replace('; upgrade-insecure-requests', ''));
  }
  if (/html|css|javascript|json|svg|wasm|text|xml/.test(res.getHeader('Content-Type')) && /\bbr\b/.test(req.headers['accept-encoding'] ?? '')) {
    body = brotliCompressSync(body, { params: { [constants.BROTLI_PARAM_QUALITY]: 5 } });
    res.setHeader('Content-Encoding', 'br');
  }
  res.writeHead(status).end(body);
}).listen(port, '127.0.0.1', () => console.log(`http://127.0.0.1:${port}`));

import { defineConfig } from 'astro/config';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  site: 'https://tokwisp.web.app',
  build: { inlineStylesheets: 'never', format: 'file' },
  trailingSlash: 'never',
  devToolbar: { enabled: false },
  // Prism marks code with classes. Shiki writes style attributes, which the site's CSP refuses.
  markdown: { syntaxHighlight: 'prism' },
  vite: {
    plugins: [tailwindcss()],
    build: { assetsInlineLimit: 0 },
    server: { fs: { allow: ['../..'] } },
  },
});

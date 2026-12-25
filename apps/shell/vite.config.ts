import { applet } from '@node-black/applet-web/build';
import { settings } from '@node-black/settings/vite';
import { wordFrame } from '@node-black/word/vite';
import { early } from '@node-black/ui/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// `app.ts` builds this into every app. The pages that try and measure a phone are only in builds for ourselves.
const pages = process.env['NBK_TRY'] ? ['index.html', 'try.html', 'lists.html'] : ['index.html'];

export default defineConfig({
  root: 'web',
  plugins: [react(), early({ plain: ['invite', 'in'] }), applet(), wordFrame(), settings()],
  base: '/',
  clearScreen: false,
  // An app for ourselves loads its pages from here: `src/vite.rs`.
  server: { port: 5183, strictPort: true, hmr: { protocol: 'ws', host: 'localhost', clientPort: 5183 } },
  build: { outDir: '../dist', emptyOutDir: true, target: 'es2022', rollupOptions: { input: pages.map((one) => new URL(`./web/${one}`, import.meta.url).pathname) } },
});

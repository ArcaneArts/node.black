import { createHash } from 'node:crypto';
import { readdirSync } from 'node:fs';
import { applet } from '@node-black/applet-web/build';
import { settings } from '@node-black/settings/vite';
import { isWordFrame, wordFrame } from '@node-black/word/vite';
import { early } from '@node-black/ui/vite';
import react from '@vitejs/plugin-react';
import { defineConfig, type Plugin } from 'vite';

/** Writes the service worker with the names of all files in it, so the app
 * opens without a connection, also the parts nobody has opened yet. */
function offline(): Plugin {
  return {
    name: 'offline',
    apply: 'build',
    generateBundle(_, bundle) {
      // Only for the pages of a PDF, on a phone. The browser keeps them once they
      // were used, and nobody else has to load two megabytes. The frame for small apps
      // is of no use without the server.
      const rare = /\.bcmap$|assets\/(pdf|pages|jbig2|openjpeg|qcms)[.\w-]*$/;
      const files = [...Object.keys(bundle).filter((one) => !rare.test(one) && !isWordFrame(one) && !one.startsWith('frames/')), ...readdirSync(new URL('./public/', import.meta.url))].filter((one) => !one.endsWith('.map')).map((one) => `/${one}`).sort();
      const version = createHash('sha256').update(files.join('\n')).digest('hex').slice(0, 12);
      this.emitFile({ type: 'asset', fileName: 'sw.js', source: worker(version, files.filter((one) => one !== '/index.html')) });
    },
  };
}

const worker = (version: string, files: string[]) => `// Made by vite.config.ts. Keeps the app itself on this device. What is in the
// organization is kept by the app and never passes through here.
const NAME = 'app-${version}';
const FILES = ${JSON.stringify(files)};
// What the server answers by itself.
const SERVER = /^\\/(v1|auth|uploads|mcp|dav|git|open\\/[^/]+\\/v1)(\\/|$)/;
addEventListener('install', (e) => e.waitUntil(caches.open(NAME).then((cache) => cache.addAll(['/', ...FILES])).then(() => skipWaiting())));
addEventListener('activate', (e) => e.waitUntil(caches.keys().then((all) => Promise.all(all.filter((one) => one.startsWith('app-') && one !== NAME).map((one) => caches.delete(one)))).then(() => clients.claim())));
addEventListener('fetch', (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== 'GET' || url.origin !== location.origin || SERVER.test(url.pathname)) return;
  // A new version is used as soon as it is there. Without a connection the last one opens.
  if (e.request.mode === 'navigate') e.respondWith(fetch(e.request).catch(() => caches.match('/', { cacheName: NAME })));
  else if (FILES.includes(url.pathname)) e.respondWith(caches.match(url.pathname, { cacheName: NAME }).then((had) => had ?? fetch(e.request)));
});
`;

// `--mode made-up` is the app without a server, for trying it, for the checks
// and for the pictures. It goes in a folder of its own, so it is never sent by
// a server by mistake.
export default defineConfig(({ command, mode }) => ({
  plugins: [react(), early({ plain: ['open', 'invite', 'in'], cookie: command === 'build' && mode !== 'made-up' }), applet(), wordFrame(), settings(), offline()],
  // The made-up organization is large, and nobody downloads it. In the real one, a
  // warning mostly means that something came in which only one page needs.
  build: mode === 'made-up' ? { chunkSizeWarningLimit: 2000, outDir: 'dist-made-up' } : { chunkSizeWarningLimit: 600, outDir: 'dist' },
  server: { proxy: Object.fromEntries(['/v1', '/auth', '/uploads'].map((path) => [path, { target: 'http://127.0.0.1:4747', changeOrigin: false, ws: true }])) },
}));

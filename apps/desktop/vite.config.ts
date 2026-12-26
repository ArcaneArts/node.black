import { early } from '@node-black/ui/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// The window of the tray. `apps/shell/app.ts` puts it into the desktop app, beside the page of the
// app itself, so its files are in a folder of their own.
const page = (name: string) => new URL(`./web/${name}.html`, import.meta.url).pathname;

// `--mode looks` adds the first pages with made-up answers, for pictures and checks. An app never
// has those.
export default defineConfig(({ mode }) => ({
  root: 'web',
  plugins: [react(), early()],
  base: './',
  build: { outDir: '../dist', emptyOutDir: true, target: 'es2022', rollupOptions: { input: mode === 'looks' ? [page('tray'), page('look')] : page('tray') } },
}));

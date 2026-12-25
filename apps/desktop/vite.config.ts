import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

// The window of the tray. `apps/shell/app.ts` puts it into the desktop app, beside the page of the
// app itself, so its files are in a folder of their own.
export default defineConfig({
  root: 'web',
  plugins: [react()],
  base: './',
  build: { outDir: '../dist', emptyOutDir: true, target: 'es2022', rollupOptions: { input: new URL('./web/tray.html', import.meta.url).pathname } },
});

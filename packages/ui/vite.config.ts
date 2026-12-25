import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';
import { early } from './vite.ts';

/** Serves and builds the workbench. The components themselves are used as
 * source by whatever app imports them. */
export default defineConfig({
  plugins: [react(), early()],
  build: { chunkSizeWarningLimit: 1500 },
});

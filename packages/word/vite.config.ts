import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';
import { wordFrame } from './vite.ts';

export default defineConfig({ root: 'workbench', plugins: [react(), wordFrame()], build: { outDir: '../dist', emptyOutDir: true, chunkSizeWarningLimit: 2000 } });

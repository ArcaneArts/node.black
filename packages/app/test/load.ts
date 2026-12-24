import { after } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { createServer } from 'vite';

// The components bring their own styles, which Node cannot read. Vite can.
// The icons are read from their one large file instead of from 1,700 small ones.
const icons = fileURLToPath(new URL('../node_modules/lucide-react/dist/cjs/lucide-react.js', import.meta.url));
const vite = await createServer({ root: fileURLToPath(new URL('..', import.meta.url)), plugins: [{ name: 'icons', enforce: 'pre', resolveId: (id) => (id === 'lucide-react' ? { id: pathToFileURL(icons).href, external: true } : null) }], configFile: false, logLevel: 'warn', appType: 'custom', server: { middlewareMode: true, hmr: false, ws: false, watch: null }, optimizeDeps: { noDiscovery: true } });
after(() => vite.close());

export const load = <T>(file: string): Promise<T> => vite.ssrLoadModule(file) as Promise<T>;

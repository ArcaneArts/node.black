// Puts `early.ts` into a page as a plain script that the browser runs before it
// draws. It is a file of its own, because no page of ours may run a script that
// is written into it.

import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { build, type Plugin } from 'vite';

const FILE = fileURLToPath(new URL('./early.ts', import.meta.url));

export interface Early {
  /** Pages for people without an account, by the first part of their address. They
   * have no colors, whoever uses the device otherwise. */
  plain?: readonly string[];
  /** Whether our server hands out the page. It then says who is signed in. */
  cookie?: boolean;
}

async function made({ plain = [], cookie = false }: Early): Promise<string> {
  const [first] = [await build({
    configFile: false, logLevel: 'warn', mode: 'production', define: { EARLY: JSON.stringify({ plain, cookie }) }, root: fileURLToPath(new URL('.', import.meta.url)),
    build: { write: false, minify: true, modulePreload: false, rollupOptions: { input: FILE, output: { format: 'iife' } } },
  })].flat();
  const chunk = first && 'output' in first ? first.output.find((one) => one.type === 'chunk') : undefined;
  if (!chunk) throw new Error('The script for the first colors was not built');
  return chunk.code;
}

export function early(how: Early = {}): Plugin {
  let base = '/';
  let serving = false;
  let code: Promise<string> | undefined;
  let at = 'early.js';
  return {
    name: 'early',
    configResolved(config) { base = config.base; serving = config.command === 'serve'; },
    async buildStart() {
      code ??= made(how);
      if (serving) return;
      const source = await code;
      at = `assets/early-${createHash('sha256').update(source).digest('hex').slice(0, 8)}.js`;
      this.emitFile({ type: 'asset', fileName: at, source });
    },
    configureServer(server) {
      server.middlewares.use('/early.js', (_, response, next) => {
        (code ??= made(how)).then((text) => { response.setHeader('content-type', 'text/javascript'); response.end(text); }, next);
      });
    },
    transformIndexHtml: () => [{ tag: 'script', attrs: { src: `${base}${at}` }, injectTo: 'head' }],
  };
}

// Puts the locked frame together: one page with everything in it, because the
// page itself may load nothing. The app that shows small apps adds `applet()` to
// its Vite config, and the page is at `/frames/applet.html`.

import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import react from '@vitejs/plugin-react';
import { build, type Plugin, type Rollup } from 'vite';

const at = (path: string): string => fileURLToPath(new URL(path, import.meta.url));
export const PAGE = 'frames/applet.html';

interface Built {
  code: string;
  css: string;
}

/** One file in, one script out, with nothing left to load. */
async function pack(entry: string, name: string, define: Record<string, string> = {}): Promise<Built> {
  const out = await build({
    configFile: false, logLevel: 'warn', root: at('..'), publicDir: false, plugins: [react()],
    define: { 'process.env.NODE_ENV': '"production"', ...define },
    build: { write: false, target: 'es2022', cssCodeSplit: false, chunkSizeWarningLimit: 3000, lib: { entry, formats: ['iife'], name, fileName: name } },
  });
  const files = (Array.isArray(out) ? out : [out]).flatMap((one) => (one as Rollup.RollupOutput).output);
  const code = files.find((one) => one.type === 'chunk');
  const css = files.find((one) => one.type === 'asset' && one.fileName.endsWith('.css'));
  if (code?.type !== 'chunk') throw new Error(`${entry} gave no script`);
  return { code: code.code, css: css?.type === 'asset' ? String(css.source) : '' };
}

/** What a worker needs before the code of an app. */
export const kitForWorker = async (): Promise<string> => (await pack(at('../src/kit/worker.ts'), 'kit')).code;
/** The same for the server, which tries an app without a browser. */
export const kitForServer = async (): Promise<string> => (await pack(at('../src/kit/words.ts'), 'kit')).code;

/** A policy for the page itself, next to the one the server sends with it. Two
 * policies hold together, so this one can only take away. Our own script is
 * named by its hash, and nothing else may run in the page. The worker has the
 * same policy: it may not load, turn text into code, or reach anybody. */
const policy = (script: string): string => {
  const hash = createHash('sha256').update(script).digest('base64');
  return `default-src 'none'; script-src 'sha256-${hash}'; worker-src blob:; style-src 'unsafe-inline'; form-action 'none'`;
};

/** `kit` is another one in place of ours, for a test that plays a worker which
 * somebody took over. */
export async function frame(kit?: string): Promise<string> {
  const { code, css } = await pack(at('../src/frame/frame.tsx'), 'frame', { __KIT__: JSON.stringify(kit ?? await kitForWorker()) });
  // Neither may end the tag it is in.
  const script = code.replace(/<(\/script|script|!--)/gi, '\\x3C$1');
  const style = `${css}${readFileSync(at('./frame.css'), 'utf8')}`.replace(/<\//g, '<\\/');
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${policy(script)}"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="color-scheme" content="light dark"><title>App</title><style>${style}</style></head><body><div id="root"></div><script>${script}</script></body></html>`;
}

/** What the server sends with the page. Whoever serves it in another way, such as
 * a development server, has to send the same. */
export const HEADERS: Readonly<Record<string, string>> = {
  'Content-Type': 'text/html; charset=utf-8',
  'Content-Security-Policy': "sandbox allow-scripts allow-forms; default-src 'none'; script-src 'unsafe-inline'; worker-src blob:; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'; frame-ancestors 'self'",
  'Referrer-Policy': 'no-referrer',
  'X-Content-Type-Options': 'nosniff',
};

export function applet(): Plugin {
  let made: Promise<string> | undefined;
  return {
    name: 'applet',
    async generateBundle() {
      this.emitFile({ type: 'asset', fileName: PAGE, source: await frame() });
    },
    configureServer(server) {
      server.middlewares.use(`/${PAGE}`, (_, answer) => {
        made ??= frame();
        made.then((page) => {
          for (const [name, value] of Object.entries(HEADERS)) answer.setHeader(name, value);
          answer.end(page);
        }, (e: unknown) => { answer.statusCode = 500; answer.end(String(e)); });
      });
    },
  };
}

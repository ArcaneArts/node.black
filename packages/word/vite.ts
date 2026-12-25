// Builds what runs in the frame for Word files. It is one plain script, because
// a frame without an address may load a script, and no module.

import { createHash } from 'node:crypto';
import { globSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build, type Plugin } from 'vite';

const ID = 'virtual:word-frame';
const HERE = fileURLToPath(new URL('.', import.meta.url));
const need = createRequire(import.meta.url);
/** Not used by anybody's documents much, and under a license of its own. */
const LEFT_OUT = /^TeXGyre/;

/** What only the page of a Word file needs. Nobody downloads it ahead of time. */
export const isWordFrame = (file: string): boolean => file.includes('word-frame/');

function files(): Map<string, Uint8Array> {
  const fonts = join(dirname(need.resolve('@docx-editor.dev/fonts/package.json')), 'assets');
  const out = new Map<string, Uint8Array>(readdirSync(fonts).filter((one) => !LEFT_OUT.test(one)).map((one) => [one, readFileSync(join(fonts, one))]));
  out.set('harfbuzz.wasm', readFileSync(need.resolve('@docx-editor.dev/core/harfbuzz.wasm')));
  return out;
}

/** What the licenses of the fonts and the editor want to travel with them. */
function licenses(): Map<string, Uint8Array> {
  const [core, fonts] = ['core', 'fonts'].map((one) => dirname(need.resolve(`@docx-editor.dev/${one}/package.json`))) as [string, string];
  const texts = [join(core, 'LICENSE'), join(core, 'THIRD_PARTY_NOTICES.md'), join(core, 'licenses/HarfBuzz-COPYING.txt'), ...globSync('licenses/*{Caladea,Liberation,Carlito,Selawik,NotoSans}*', { cwd: fonts }).map((one) => join(fonts, one))];
  return new Map(texts.map((one) => [basename(one), readFileSync(one)]));
}

/** Building it takes a while, and it hardly ever changes. So it is kept under the
 * name of everything that goes into it. */
async function scriptOf(minify: boolean): Promise<string> {
  const into = createHash('sha256').update(String(minify));
  for (const one of ['package.json', 'vite.ts', ...globSync('{frame/*,src/line.ts,src/keep/*}', { cwd: HERE }).sort()]) into.update(one).update(readFileSync(join(HERE, one)));
  for (const one of ['core', 'fonts']) into.update(readFileSync(need.resolve(`@docx-editor.dev/${one}/package.json`)));
  const kept = join(HERE, 'node_modules/.cache/word-frame', `${into.digest('hex').slice(0, 24)}.js`);
  try {
    return readFileSync(kept, 'utf8');
  } catch {
    const made = await makeScript(minify);
    mkdirSync(dirname(kept), { recursive: true });
    writeFileSync(kept, made);
    return made;
  }
}

async function makeScript(minify: boolean): Promise<string> {
  const made = await build({
    configFile: false, root: HERE, logLevel: 'warn', mode: 'production',
    plugins: [{
      // A plain script has no address of its own. Its files come over the line.
      name: 'no-address', enforce: 'pre',
      transform: (code) => (code.includes('import.meta') ? { code: code.replaceAll('import.meta', 'globalThis.frameMeta'), map: null } : undefined),
    }],
    build: { write: false, minify, modulePreload: false, chunkSizeWarningLimit: 9000, rollupOptions: { input: join(HERE, 'frame/frame.ts'), output: { format: 'es', codeSplitting: false } } },
  });
  const [first] = [made].flat();
  const chunks = first && 'output' in first ? first.output.filter((one) => one.type === 'chunk') : [];
  if (chunks.length !== 1 || !chunks[0]) throw new Error(`The frame for Word files came out as ${chunks.length} scripts`);
  // Some of it waits while it starts, which only a function may do in a plain script.
  return `globalThis.frameMeta={url:'https://frame.invalid/x'};(async()=>{${chunks[0].code}\n})();`;
}

export function wordFrame(): Plugin {
  let serving = false;
  let made: Promise<string> | undefined;
  return {
    name: 'word-frame',
    configResolved: (config) => { serving = config.command === 'serve'; },
    resolveId: (id) => (id === ID ? `\0${ID}` : undefined),
    async load(id) {
      if (id !== `\0${ID}`) return undefined;
      made ??= scriptOf(!serving);
      const all = new Map<string, string | Uint8Array>([['frame.js', await made], ...files()]);
      const where = (name: string, source: string | Uint8Array) => {
        if (serving) return JSON.stringify(`/word-frame/${name}`);
        const dot = name.lastIndexOf('.');
        const fileName = `assets/word-frame/${name.slice(0, dot)}-${createHash('sha256').update(source).digest('hex').slice(0, 8)}${name.slice(dot)}`;
        this.emitFile({ type: 'asset', fileName, source });
        return JSON.stringify(`/${fileName}`);
      };
      if (!serving) for (const [name, source] of licenses()) this.emitFile({ type: 'asset', fileName: `assets/word-frame/licenses/${name}`, source });
      const lines = [...all].map(([name, source]) => [name, where(name, source)] as const);
      return `export const script = ${lines[0]?.[1]};\nexport const assets = {${lines.slice(1).map(([name, at]) => `${JSON.stringify(name)}: ${at}`).join(', ')}};`;
    },
    configureServer(server) {
      server.middlewares.use('/word-frame', (request, response, next) => {
        const name = (request.url ?? '').split('?')[0]?.slice(1) ?? '';
        const send = (type: string, body: string | Uint8Array) => { response.setHeader('content-type', type); response.end(body); };
        if (name === 'frame.js') return void (made ??= scriptOf(false)).then((code) => send('text/javascript', code), next);
        const found = files().get(name);
        if (!found) return next();
        send(name.endsWith('.wasm') ? 'application/wasm' : 'font/ttf', found);
      });
    },
  };
}

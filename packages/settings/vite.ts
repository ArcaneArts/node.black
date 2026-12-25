// Puts the WebAssembly in an app. `virtual:nbk-settings` is its address.

import type { Plugin } from 'vite';
import { make } from './make.ts';

const ID = 'virtual:nbk-settings';
const AT = '/nbk-settings.wasm';

export function settings(): Plugin {
  let serving = false;
  return {
    name: 'nbk-settings',
    configResolved: (config) => { serving = config.command === 'serve'; },
    resolveId: (id) => (id === ID ? `\0${ID}` : undefined),
    load(id) {
      if (id !== `\0${ID}`) return undefined;
      if (serving) return `export default ${JSON.stringify(AT)};`;
      const file = this.emitFile({ type: 'asset', name: 'settings.wasm', source: make() });
      return `export default import.meta.ROLLUP_FILE_URL_${file};`;
    },
    configureServer(server) {
      server.middlewares.use(AT, (_request, response) => {
        response.setHeader('content-type', 'application/wasm');
        response.end(make());
      });
    },
  };
}

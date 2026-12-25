// Puts the WebAssembly in an app, inside of a script that is only loaded with it.
// The apps for phones and desktops may not fetch anything, not even from
// themselves, and this way they have nothing to fetch.

import type { Plugin } from 'vite';
import { make } from './make.ts';

const ID = 'virtual:nbk-settings';

export function settings(): Plugin {
  return {
    name: 'nbk-settings',
    resolveId: (id) => (id === ID ? `\0${ID}` : undefined),
    load: (id) => (id === `\0${ID}` ? `export default ${JSON.stringify(Buffer.from(make()).toString('base64'))};` : undefined),
  };
}

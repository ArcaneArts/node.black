// Every file there is to try: ours, and public ones from the tests of Apache POI
// (Apache-2.0, `poi-`) and python-docx (MIT, `pyd-`).

import { readdirSync, readFileSync } from 'node:fs';
import { MADE } from './made.ts';

const PUBLIC = new URL('./public/', import.meta.url);
export const ALL: ReadonlyMap<string, Uint8Array> = new Map([
  ...Object.entries(MADE).map(([name, make]) => [name, make()] as const),
  ...readdirSync(PUBLIC).filter((one) => one.endsWith('.docx')).map((one) => [one.replace('.docx', ''), new Uint8Array(readFileSync(new URL(one, PUBLIC)))] as const),
]);

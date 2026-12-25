// A Word file is a zip with XML inside. It comes from anybody, so how much may
// come out of it is decided before anything is unpacked.

import { unzipSync, type Zippable, zipSync } from 'fflate';

export type Parts = Map<string, Uint8Array>;

const MOST_PARTS = 10_000;
const MOST_BYTES = 400 << 20;
/** These are packed already. */
const PACKED = /\.(?:png|jpe?g|gif|webp|mp4|zip|docx|xlsx|pptx)$/i;
/** What every program writes into a Word file, because nobody asked for the time. */
const NO_TIME = new Date(1980, 0, 1);

export function unpack(bytes: Uint8Array): Parts {
  let [count, all] = [0, 0];
  const got = unzipSync(bytes, {
    filter: ({ name, originalSize }) => {
      count += 1;
      all += originalSize;
      if (count > MOST_PARTS || all > MOST_BYTES) throw new Error('too large');
      return !name.endsWith('/');
    },
  });
  return new Map(Object.entries(got).map(([name, part]) => [name.replace(/^\/+/, ''), part]));
}

export function pack(parts: Parts): Uint8Array {
  const out: Zippable = {};
  for (const [name, part] of parts) out[name] = [part, { level: PACKED.test(name) ? 0 : 6, mtime: NO_TIME }];
  return zipSync(out);
}

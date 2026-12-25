// Where the bytes of a log come from: the file as it is stored, a part at a time,
// or what is packed in a `.gz`, which the server goes through first.

import { type Client, type Entry, nodeOf, partOf, Problem, refInto, Unreachable } from '@node-black/client';
import { isPacked } from '../what.ts';

export interface About {
  /** How much of it can be read by now. */
  bytes: number;
  /** Whether that is all of it. */
  done: boolean;
  /** How far the server got through what is packed. */
  packed: { read: number; of: number } | null;
  /** Why it ends too early. */
  wrong: string | null;
}
export interface Hits {
  /** Where the words are, once for each line. */
  hits: number[];
  /** Every line that starts before this was looked at. */
  looked: number;
}

export interface Source {
  /** Unlike that of anything else. */
  id: string;
  /** How long it is, if that is known without asking. */
  size: number | null;
  about(signal: AbortSignal): Promise<About>;
  read(from: number, to: number, signal: AbortSignal): Promise<Uint8Array>;
  find(from: number, to: number, words: string, exact: boolean, signal: AbortSignal): Promise<Hits>;
}

/** The words, so that nothing in them means something in a path. */
const asPath = (words: string) => encodeURIComponent(words).replaceAll('.', '%2E');

/** `past` is for a version from before. Only a file as it is stored has those. */
export function sourceOf(client: Client, node: Pick<Entry, 'ref' | 'name' | 'rev' | 'bytes'>, past?: number): Source {
  const packed = isPacked(node.name);
  const rev = past ?? node.rev;
  const part = partOf(node.ref);
  const inside = part.kind === 'path' ? `${part.path}/` : '';
  const below = (path: string) => refInto(nodeOf(node.ref), `${inside}${path}`);
  const ref = packed ? below(`inside/${node.name.slice(0, -3) || 'contents'}`) : node.ref;
  const ask = async <T>(path: string, signal: AbortSignal): Promise<T> => {
    const { text } = await client.wire.run('read', { ref: below(path) }, { signal });
    return JSON.parse(text ?? 'null') as T;
  };
  return {
    id: `${node.ref} ${rev}`,
    size: packed || past !== undefined || inside !== '' ? null : (node.bytes ?? 0),
    async about(signal) {
      if (past === undefined) return ask('log.json', signal);
      const { blob } = await client.wire.run('read', { ref, rev: past, from: 0, to: 0 }, { signal });
      return { bytes: blob?.bytes ?? 0, done: true, packed: null, wrong: null };
    },
    find: (from, to, words, exact, signal) => ask(`log/find${exact ? '-exact' : ''}/${from}/${to}/${asPath(words)}`, signal),
    async read(from, to, signal) {
      if (to <= from) return new Uint8Array();
      const address = client.wire.address({ ref, from, to, ...(!packed && rev !== null && { rev }) });
      let got: Response;
      try {
        got = await fetch(address, { signal, credentials: 'same-origin' });
      } catch (e) {
        if (signal.aborted) throw e;
        throw new Unreachable();
      }
      if (!got.ok) throw [502, 503, 504].includes(got.status) ? new Unreachable() : new Problem((await got.json().catch(() => ({ error: 'broken', why: `the server answered ${got.status}` }))) as Problem['wrong']);
      return new Uint8Array(await got.arrayBuffer());
    },
  };
}

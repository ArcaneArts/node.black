// A path in what somebody writes, such as `/booking/how it works.md`, becomes a
// link once it leads somewhere. Names can have spaces, so only the server knows
// where a path ends.

import { type Client, Problem } from '@node-black/client';

/** What could be a path, and where it may end: before a space or a sign, or at
 * the end of what was written. The longest comes first. */
export function pathsIn(text: string): string[] {
  // Not in code, and not in a link that is one already.
  const plain = text.replace(/```[\s\S]*?(```|$)|`[^`\n]*`|!?\[[^\]\n]*\]\([^)\n]*\)|https?:\/\/\S+/g, (all) => '\0'.repeat(all.length));
  const out: string[] = [];
  for (const found of plain.matchAll(/(^|[\s(])\/[^\s/\0]/g)) {
    const index = found.index + (found[1]?.length ?? 0);
    const line = /^[^\n\0]*/.exec(plain.slice(index))?.[0].slice(0, 300) ?? '';
    const ends = [...line.matchAll(/(?=[\s),;:!?]|\.(?:\s|$)|$)/g)].map((one) => one.index).filter((end) => end > 1 && !/[,;:]/.test(line[end - 1] ?? ''));
    // Behind a name that is not finished yet, nobody has to be asked.
    out.push(...ends.reverse().slice(0, 12).map((end) => line.slice(0, end).trimEnd()));
  }
  return [...new Set(out)];
}

export interface PathLinks {
  /** Call it with the whole text after every change. */
  look: (text: string) => void;
  /** The text as it goes out. A folder at its very end is a link only now,
   * because more of the path could have followed. */
  finish: (text: string) => string;
}

/** Looks up paths while somebody writes, each only once. `swap` puts a link in
 * the place of a path. */
export function pathLinks(client: Client, swap: (words: string, by: string) => void): PathLinks {
  const known = new Map<string, Promise<string | null>>();
  const found = new Map<string, string>();
  const linkTo = (path: string): Promise<string | null> => {
    const had = known.get(path);
    if (had) return had;
    const asked = client.ask('get', { ref: path }).then(({ ref, name }) => {
      const link = `[${name.replace(/[[\]\\]/g, '\\$&')}](${ref})`;
      found.set(path, link);
      return link;
    }, (e: unknown) => {
      // Without an answer it can be asked again.
      if (!(e instanceof Problem)) known.delete(path);
      return null;
    });
    known.set(path, asked);
    return asked;
  };
  let timer: ReturnType<typeof setTimeout> | undefined;
  let latest = '';
  const look = (text: string) => {
    clearTimeout(timer);
    latest = text;
    if (!text.includes('/')) return;
    timer = setTimeout(() => {
      void (async () => {
        for (const path of pathsIn(text)) {
          const link = await linkTo(path);
          if (latest !== text) return;
          // More of it can follow as long as nothing stands after it.
          if (link && (!text.endsWith(path) || path.includes('.'))) return swap(path, link);
        }
      })();
    }, 200);
  };
  const finish = (text: string): string => {
    const path = pathsIn(text).find((one) => found.has(one));
    if (path === undefined) return text;
    const at = text.lastIndexOf(path);
    return finish(text.slice(0, at) + found.get(path) + text.slice(at + path.length));
  };
  return { look, finish };
}

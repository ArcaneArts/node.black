// Pointing at things. A ref survives renaming and moving, a path does not.
// Everything that is saved uses refs.

import type { Entry, Ref } from './generated.ts';

export type Part = { kind: 'node' } | { kind: 'path'; path: string } | { kind: 'record'; type: string; id: string };

/** `node:k29x`, from the ID of a node or a user. */
export const refOf = (id: string): Ref => (isRef(id) ? id : `node:${id}`);
export const isRef = (text: string): text is Ref => text.startsWith('node:');

/** The ID of the node that a ref leads to or into. */
export function nodeOf(ref: string): string {
  const rest = ref.replace(/^node:/, '');
  const end = rest.search(/[/#]/);
  return end < 0 ? rest : rest.slice(0, end);
}

/** What somebody typed by hand may not be written right. */
const read = (text: string): string => {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
};

/** What in the node it is. */
export function partOf(ref: string): Part {
  const rest = ref.replace(/^node:/, '').slice(nodeOf(ref).length);
  if (rest.startsWith('/')) return { kind: 'path', path: read(rest.slice(1)) };
  const found = /^#([^/]+)\/(.*)$/.exec(rest);
  return found ? { kind: 'record', type: found[1] ?? '', id: read(found[2] ?? '') } : { kind: 'node' };
}

// The same characters that `nbk-core` leaves as they are.
const escape = (text: string) => [...text].map((c) => (/[A-Za-z0-9\-._~/@+=,]/.test(c) ? c : [...new TextEncoder().encode(c)].map((byte) => `%${byte.toString(16).toUpperCase().padStart(2, '0')}`).join(''))).join('');

/** Something a driver lists: `node:k29x/src/main.rs` */
export const refInto = (node: string, path: string): Ref => `node:${nodeOf(node)}/${escape(path)}`;
/** A record: `node:k29x#event/ev1` */
export const refToRecord = (node: string, type: string, id: string): Ref => `node:${nodeOf(node)}#${type}/${escape(id)}`;

/** A ref to a part of a node, the other way round from `partOf`. */
export const refWith = (node: string, part: Part): Ref => (part.kind === 'path' ? refInto(node, part.path) : part.kind === 'record' ? refToRecord(node, part.type, part.id) : refOf(nodeOf(node)));

type Placed = Pick<Entry, 'ref' | 'above' | 'name'>;
/** The organization itself. It has this ID everywhere. */
export const TOP: Ref = 'node:top';
/** Whether there is a path to it. Somebody who cannot open the top sees the way
 * only from the first folder they can open, and that is not a path. */
export const hasPath = ({ ref, above }: Placed): boolean => (above[0]?.ref ?? ref) === TOP;

/** Where a node is, for people to read. The organization itself is `/`. Without
 * a path it is the way they can see, and begins without a slash. */
export function pathOf(entry: Placed): string {
  if (entry.ref === TOP) return '/';
  const names = [...entry.above.map((one) => one.name), entry.name];
  return hasPath(entry) ? `/${names.slice(1).join('/')}` : names.join('/');
}
/** What to call a node in a command: its path, or its ref if it has none. */
export const targetOf = (entry: Placed): string => (hasPath(entry) ? pathOf(entry) : entry.ref);

// What a repository answers with, and what its addresses mean. Nothing here
// needs a browser. The answers are made by `src/driver/look.rs`.

import type { Who } from '@node-black/ui';

/** Somebody the way Git knows them. Anybody can write any name there. */
export interface Person {
  name: string;
  email: string;
  time: number;
}
export interface Commit {
  id: string;
  parents: string[];
  author: Person;
  committer: Person;
  title: string;
  body: string;
}
export interface Branch {
  name: string;
  commit: Commit;
  default: boolean;
  /** Commits it has and the main one does not, and the other way round. */
  ahead: number | null;
  behind: number | null;
}
export interface Tag {
  name: string;
  commit: Commit | null;
  message: string | null;
}
export interface FileChange {
  what: 'added' | 'removed' | 'changed' | 'renamed' | 'replaced';
  path: string;
  was: string | null;
  /** How many lines are new and how many are gone. Null if it is no text. */
  lines: [number, number] | null;
}

/** A place in a repository: which version of it, and where in that. */
export interface Place {
  /** A branch, or the ID of a commit. */
  name: string;
  /** It is a commit, which never changes. */
  fixed: boolean;
  /** Empty for the top. */
  path: string;
}

/** Takes `fix/login/src/main.rs` apart. Git allows no branch `fix` next to
 * `fix/login`, so there is never more than one way to do it. Null if there is no
 * such branch. */
export function placeOf(path: string, branches: readonly Pick<Branch, 'name'>[]): Place | null {
  const [first = '', ...rest] = path.split('/');
  if (/^[0-9a-f]{40}$/.test(first)) return { name: first, fixed: true, path: rest.join('/') };
  const found = branches.find((one) => path === one.name || path.startsWith(`${one.name}/`));
  return found ? { name: found.name, fixed: false, path: path.slice(found.name.length + 1) } : null;
}
export const pathOf = ({ name, path }: Pick<Place, 'name' | 'path'>): string => (path ? `${name}/${path}` : name);

/** The first seven letters say which one it is, for people. */
export const short = (id: string): string => id.slice(0, 7);
/** Whoever is in a commit has no account that we know of. */
export const whoIs = ({ name, email }: Person): Who => ({ name, address: email });
export const endOf = (path: string): string => path.slice(path.lastIndexOf('/') + 1);

/** Where a link in a file leads: `../docs/a.md` in `src/README.md` is
 * `docs/a.md`. Null if it leads somewhere else than into the repository. */
export function inside(file: string, link: string): string | null {
  if (/^[a-z][a-z0-9+.-]*:|^\/\/|^#/i.test(link)) return null;
  const out = link.startsWith('/') ? [] : file.split('/').slice(0, -1);
  for (const part of (link.split(/[?#]/)[0] ?? '').split('/')) {
    if (part === '..' && out.pop() === undefined) return null;
    if (part && part !== '.' && part !== '..') out.push(read(part));
  }
  return out.join('/');
}
const read = (part: string): string => {
  try {
    return decodeURIComponent(part);
  } catch {
    return part;
  }
};

/** `12-20` in an address. */
export function linesOf(text: string | null): [number, number] | null {
  const found = /^(\d{1,9})(?:-(\d{1,9}))?$/.exec(text ?? '');
  if (!found) return null;
  const [from, to] = [Number(found[1]), Number(found[2] ?? found[1])];
  return from < 1 ? null : from <= to ? [from, to] : [to, from];
}

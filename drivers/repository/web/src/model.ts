// What a repository answers with, and what its addresses mean. Nothing here
// needs a browser. The answers are made by `src/driver/look.rs`.

import type { NodeRecord } from '@node-black/client';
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
  /** What kind of thing it is now, and the ID of its contents. */
  new: [string, string] | null;
}

/** A pull request, as its record says it. */
export interface Pull {
  id: string;
  number: number;
  title: string;
  text: string;
  author: string;
  from: string;
  into: string;
  /** Its newest commit, and once it is over the last one it had. */
  head: string;
  state: 'open' | 'merged' | 'closed';
  draft: boolean;
  reviewers: readonly string[];
  labels: readonly string[];
  opened: number;
  ended: number | null;
  /** Who ended it. */
  by: string | null;
}
const words = (value: unknown): string => (typeof value === 'string' ? value : '');
const all = (value: unknown): string[] => (Array.isArray(value) ? value.map(String) : []);
export function pullOf({ id, fields }: NodeRecord): Pull {
  const state = words(fields.state);
  return {
    id, number: Number(fields.number ?? 0), title: words(fields.title), text: words(fields.text), author: words(fields.author), from: words(fields.from), into: words(fields.into), head: words(fields.head),
    state: state === 'merged' || state === 'closed' ? state : 'open', draft: fields.draft === true, reviewers: all(fields.reviewers), labels: all(fields.labels),
    opened: Number(fields.opened ?? 0), ended: typeof fields.ended === 'number' ? fields.ended : null, by: words(fields.by) || null,
  };
}

/** What has to be true before a branch changes. */
export interface Rule {
  /** A name, or a pattern such as `release/*`. */
  branches: string;
  keepHistory: boolean;
  keep: boolean;
  throughPull: boolean;
  approvals: number;
  fresh: boolean;
  checks: readonly string[];
  ways: readonly string[];
  /** Whom it does not hold back. */
  except: readonly string[];
}
export const ruleOf = ({ fields }: NodeRecord): Rule => ({
  branches: words(fields.branches), keepHistory: fields.keep_history === true, keep: fields.keep === true, throughPull: fields.through_pull === true,
  approvals: Number(fields.approvals ?? 0), fresh: fields.fresh === true, checks: all(fields.checks), ways: all(fields.ways), except: all(fields.except),
});
const WAYS_IN: Readonly<Record<string, string>> = { merge: 'a merge', squash: 'one commit', rebase: 'commits put on top' };
/** A rule in words, for one line. */
export function saysRule({ keepHistory, keep, throughPull, approvals, fresh, checks, ways, except }: Rule): string {
  const said = [
    throughPull && 'changes only through a pull request',
    approvals > 0 && `needs ${approvals === 1 ? 'one approval' : `${approvals} approvals`}${fresh ? ' of the newest commit' : ''}`,
    checks.length > 0 && `${checks.join(' and ')} ${checks.length === 1 ? 'has' : 'have'} to pass`,
    ways.length > 0 && `takes only ${ways.map((one) => WAYS_IN[one] ?? one).join(' or ')}`,
    keepHistory && 'commits cannot be taken out',
    keep && 'cannot be removed',
    except.length > 0 && `not for ${except.length === 1 ? 'one person' : `${except.length} people`}`,
  ].filter((one) => one !== false).join(', ');
  return said ? said.slice(0, 1).toUpperCase() + said.slice(1) : 'Nothing is asked for yet';
}

/** What one person said about a pull request. */
export interface Review {
  id: string;
  who: string;
  says: 'approved' | 'changes' | 'comment';
  text: string;
  /** The commit they looked at. */
  commit: string;
  at: number;
  /** Somebody who can only read may say it, and it does not count. */
  counts: boolean;
}
export const reviewOf = ({ id, fields }: NodeRecord): Review => ({
  id, who: words(fields.who), says: fields.says === 'approved' || fields.says === 'changes' ? fields.says : 'comment', text: words(fields.text), commit: words(fields.commit), at: Number(fields.at ?? 0), counts: fields.counts === true,
});

export type Way = 'merge' | 'squash' | 'rebase';
/** What the driver says about bringing it in. Once it is over, only `base` and
 * `head`. */
export interface PullState {
  /** Where the two branches split. */
  base: string | null;
  head: string;
  ahead?: number;
  behind?: number;
  merges?: 'clean' | 'nothing' | 'conflicts' | 'unrelated';
  /** How many files conflict. */
  conflicts?: number;
  ways?: Way[];
  /** The way it was tried in. */
  how?: Way;
  /** What still stands in the way, in words. */
  missing?: { what: string; why: string }[];
}

/** What the driver says is missing, as a sentence for people: `tests is failed`
 * is `Tests failed`. */
export const missingIn = ({ what, why }: { what: string; why: string }): string => {
  const said = what === 'check' ? why.replace(/ is failed$/, ' failed').replace(/ is not reported$/, ' did not report yet') : why;
  return said.slice(0, 1).toUpperCase() + said.slice(1);
};

/** Why it cannot go in right now, or undefined if it can. */
export function whyNot({ merges, conflicts = 0, missing = [] }: PullState, into: string): string | undefined {
  const [first] = missing.filter((one) => one.what !== 'how');
  if (first) return missingIn(first);
  if (merges === 'conflicts') return `${conflicts === 1 ? 'One file conflicts' : `${conflicts.toLocaleString('en')} files conflict`} with ${into}`;
  if (merges === 'nothing') return `Everything is in ${into} already`;
  if (merges === 'unrelated') return `It has nothing in common with ${into}`;
  return undefined;
}

/** Where a comment on lines of a pull request points. `side` is `old` for what
 * was there before. The driver follows it from commit to commit. */
export interface Spot {
  path: string;
  commit: string;
  line: number;
  count: number;
  side?: 'old';
}
export function spotOf(place: unknown): Spot | null {
  if (typeof place !== 'object' || place === null) return null;
  const { path, commit, line, count, side } = place as Record<string, unknown>;
  if (typeof path !== 'string' || typeof commit !== 'string' || typeof line !== 'number') return null;
  return { path, commit, line, count: typeof count === 'number' ? count : 1, ...(side === 'old' && { side }) };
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

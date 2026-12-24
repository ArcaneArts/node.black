// Who has access and where it comes from, and the words for it.

import { user } from '../../data/people.ts';
import { clock, day, NOW } from '../../data/time.ts';
import type { Item, Level, Share } from '../../data/types.ts';
import { find, isLimited, pathOf, RANK, sharesAbove, sharesAt, sharesOn } from '../../shared/store.ts';
import { CONNECTS } from './people.ts';

/** One person or avatar with access, from here, from above, or both. */
export interface Entry {
  who: string;
  here: Share | undefined;
  above: Share | undefined;
  /** Whichever of the two gives more. */
  best: Share;
  /** This is their own folder. */
  owner: boolean;
}

export interface Access {
  entries: Entry[];
  /** They would come in from above, but this has its own list. */
  out: Share[];
}

export function accessTo(item: Item): Access {
  const above = new Map(sharesAbove(item.id).map((one) => [one.who, one]));
  const out = isLimited(item.id) ? [...above.values()].filter((one) => one.level !== 'admin') : [];
  for (const one of out) above.delete(one.who);
  const here = new Map(sharesAt(item.id).map((one) => [one.who, one]));
  const entries = [...new Set([...here.keys(), ...above.keys()])].flatMap((who): Entry[] => {
    const [mine, theirs] = [here.get(who), above.get(who)];
    const best = mine && theirs ? (RANK[mine.level] >= RANK[theirs.level] ? mine : theirs) : (mine ?? theirs);
    return best ? [{ who, here: mine, above: theirs, best, owner: false }] : [];
  });
  if (item.kind === 'person') {
    const who = item.id.replace(/^u-/, '');
    entries.unshift({ who, here: undefined, above: undefined, best: { on: item.id, who, level: 'admin' }, owner: true });
  }
  return { entries, out: out.filter((one) => !here.has(one.who)) };
}

/** Whoever can connect AIs to an avatar sees what it sees. */
export function connects(avatar: string): string[] {
  if (find(`u-${avatar}`)) return sharesOn(`u-${avatar}`).filter((one) => one.level === 'admin').map((one) => one.who);
  return CONNECTS[avatar] ?? [];
}

export const LEVELS: Level[] = ['read', 'write', 'admin'];
export const LEVEL: Record<Level, string> = { read: 'Read', write: 'Write', admin: 'Admin' };

/** What each level lets someone do, said for the thing being shared. */
export function can(item: Item, level: Level): string {
  const [read, write, admin] = WORDS[item.kind] ?? FILE;
  return { read, write, admin: admin ?? 'Also decide who has access, and delete for good' }[level];
}

type Words = [read: string, write: string, admin?: string];
const FILE: Words = ['Open and download it', 'Also change it, comment, and move it to the trash'];
const WORDS: Partial<Record<Item['kind'], Words>> = {
  folder: ['Open and download everything inside', 'Also add, change, comment, and move to the trash'],
  repository: ['Open and clone it', 'Also push, change and comment'],
  calendar: ['See every event', 'Also add, change and delete events'],
  inbox: ['Read every message', 'Also reply, sort, and move to the trash'],
  person: ['Open and download everything inside', 'Also add, change, comment, and move to the trash'],
  avatar: ['Open its files', 'Also change its files', 'Also connect AIs to it, and see what it sees'],
};

const NOUN: Partial<Record<Item['kind'], string>> = { folder: 'folder', repository: 'repository', calendar: 'calendar', inbox: 'inbox', person: 'folder', avatar: 'avatar' };

/** A name inside a sentence. A very long one would drown the sentence. */
export const called = (item: Item): string => (item.name.length > 32 ? `this ${NOUN[item.kind] ?? 'file'}` : item.name);

export const first = (who: string): string => user(who).name.split(' ')[0] ?? who;

const LIST = new Intl.ListFormat('en-GB', { type: 'conjunction' });
export function names(ids: string[], most = 3): string {
  const all = ids.map(first);
  return LIST.format(all.length > most ? [...all.slice(0, most - 1), `${all.length - most + 1} others`] : all);
}

const DAY = 86_400_000;
const WEEK = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];

/** Short enough for a row. */
export function ends(until: number): string {
  const days = Math.round((until - NOW) / DAY);
  if (days < 1) return `Ends at ${clock(until)}`;
  return days === 1 ? 'Ends tomorrow' : `Ends in ${days} days`;
}
/** Soon enough to be worth a color. */
export const soon = (until: number): boolean => until - NOW <= DAY;
export const dated = (at: number): string => `${WEEK[new Date(at).getUTCDay()] ?? ''} ${day(at)}`;

/** The same thing, said to the command line. */
export function command(item: Item, share: Omit<Share, 'on'>): string[] {
  const path = pathOf(item.id);
  return [
    'nbk share', /[\s,'"]/.test(path) ? `"${path}"` : path, share.who, `--as ${share.level}`,
    ...(share.onlyThis ? ['--only-this-folder'] : []),
    ...(share.until ? [`--until ${new Date(share.until).toISOString().slice(0, 10)}`] : []),
  ];
}

export const alike = (a: Share | null, b: Share | null): boolean =>
  a?.level === b?.level && Boolean(a?.onlyThis) === Boolean(b?.onlyThis) && a?.until === b?.until;

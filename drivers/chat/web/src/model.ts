// What the records of a channel mean on screen, and which stretch of a long
// channel is loaded. Nothing in here draws or asks.

import type { NodeRecord, Query } from '@node-black/client';

/** One message, read from its record. `drivers/chat/README.md` explains the
 * fields. */
export interface Said {
  id: string;
  /** Its place in the order for everyone. */
  n: number;
  /** The same number, if it is shown in the channel itself. */
  line: number | undefined;
  from: string;
  at: number;
  text: string;
  ai: boolean;
  through: string | undefined;
  thread: string | undefined;
  answers: string | undefined;
  calls: readonly string[];
  edited: boolean;
  gone: boolean;
  replies: number;
  lastAt: number | undefined;
  people: readonly string[];
  /** Files in the tree, by their refs. */
  files: readonly string[];
  /** Files that came from a device and are only in this message. */
  attached: readonly Attached[];
  pinnedBy: string | undefined;
  /** The answers, if it is a poll. Its text is the question. */
  options: readonly string[];
  many: boolean;
  until: number | undefined;
  closed: number | undefined;
  /** Somebody wrote it in another service, and `from` only brought it here. */
  brought: Brought | undefined;
  /** It is no message but a call that is over. */
  call: Called | undefined;
}
/** A call that is over. */
export interface Called {
  /** How long it was, in milliseconds. */
  time: number;
  /** Who was in it, in the order they came. */
  people: readonly string[];
}
export interface Brought {
  name: string;
  service: string;
  /** What people there thought of it. They may have no account here. */
  reactions: readonly { emoji: string; count: number; names: readonly string[] }[];
}
export interface Attached {
  /** Its contents. */
  blob: string;
  name: string;
  bytes?: number | undefined;
  width?: number | undefined;
  height?: number | undefined;
}

const text = (value: unknown): string | undefined => (typeof value === 'string' && value !== '' ? value : undefined);
const number = (value: unknown): number | undefined => (typeof value === 'number' ? value : undefined);
const texts = (value: unknown): readonly string[] => (Array.isArray(value) ? value.filter((one): one is string => typeof one === 'string') : []);

function readBrought(value: unknown): Brought | undefined {
  if (typeof value !== 'object' || value === null) return undefined;
  const { name, service, reactions } = value as Record<string, unknown>;
  const all = Array.isArray(reactions) ? (reactions as Record<string, unknown>[]) : [];
  return { name: text(name) ?? 'Somebody', service: text(service) ?? 'elsewhere', reactions: all.flatMap((one) => (text(one?.emoji) ? [{ emoji: text(one.emoji) ?? '', count: number(one.count) ?? 0, names: texts(one.names) }] : [])) };
}

export function readAttached(blobs: unknown, attached: unknown): readonly Attached[] {
  const about = Array.isArray(attached) ? (attached as Record<string, unknown>[]) : [];
  return texts(blobs).map((blob, i) => ({ blob, name: text(about[i]?.name) ?? 'A file', bytes: number(about[i]?.bytes), width: number(about[i]?.width), height: number(about[i]?.height) }));
}

/** What stands beside the name of whoever wrote it. An AI is its avatar, so nothing
 * does. An automation acts for somebody who did not write this. */
const signedBy = (fields: Record<string, unknown>): string | undefined => (fields.ai === true && fields.by_itself !== true ? undefined : text(fields.through));

export function readSaid({ id, fields }: NodeRecord): Said {
  return {
    id, n: number(fields.n) ?? 0, line: number(fields.line), from: text(fields.from) ?? '', at: number(fields.at) ?? 0, text: text(fields.text) ?? '',
    ai: fields.ai === true, through: signedBy(fields), thread: text(fields.thread), answers: text(fields.answers), calls: texts(fields.calls),
    edited: fields.edited != null, gone: fields.gone != null, replies: number(fields.replies) ?? 0, lastAt: number(fields.last_at), people: texts(fields.people),
    files: texts(fields.files), attached: readAttached(fields.blobs, fields.attached), pinnedBy: fields.pinned == null ? undefined : text(fields.pinned_by), brought: readBrought(fields.brought), call: readCall(fields.call),
    options: texts(fields.options), many: fields.many === true, until: number(fields.until), closed: number(fields.closed),
  };
}

function readCall(value: unknown): Called | undefined {
  if (typeof value !== 'object' || value === null) return undefined;
  const { started, ended, people } = value as Record<string, unknown>;
  const who = Array.isArray(people) ? people.flatMap((one: unknown) => (typeof one === 'object' && one !== null && 'user' in one ? [text(one.user) ?? []].flat() : [])) : [];
  return { time: Math.max(0, (number(ended) ?? 0) - (number(started) ?? 0)), people: who };
}

/** `called, 12 min, with Dana and Lee`: what stands after the name of whoever
 * called. */
export function aboutCall({ time, people }: Called, from: string, nameOf: (id: string) => string): string {
  const others = people.filter((id) => id !== from).map(nameOf);
  if (others.length === 0) return 'called, and nobody answered';
  const minutes = Math.round(time / 60_000);
  const long = minutes < 1 ? 'less than a minute' : minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
  return `called, ${long}, with ${others.length > 1 ? `${others.slice(0, -1).join(', ')} and ${others.at(-1)}` : others[0]}`;
}

/** A deleted message only stays on screen while a thread hangs from it. */
export const shows = (one: Said): boolean => !one.gone || one.replies > 0;
/** Whether it means whoever is looking. */
export const callsFor = (one: Said, me: string): boolean => one.from !== me && (one.calls.includes(me) || one.calls.includes('everyone'));

export interface Sign {
  sign: string;
  who: readonly string[];
}
/** What people think of each message, by its ID. The oldest sign comes first,
 * so nothing changes places while people press. */
export function readSigns(records: readonly NodeRecord[]): ReadonlyMap<string, readonly Sign[]> {
  const all = new Map<string, { sign: string; who: string[] }[]>();
  for (const { fields } of records.toSorted((a, b) => (number(a.fields.at) ?? 0) - (number(b.fields.at) ?? 0) || (a.id < b.id ? -1 : 1))) {
    const [message, sign, user] = [text(fields.message), text(fields.emoji), text(fields.user)];
    if (!message || !sign || !user) continue;
    const of = all.get(message) ?? [];
    const had = of.find((one) => one.sign === sign);
    if (had) had.who.push(user);
    else of.push({ sign, who: [user] });
    all.set(message, of);
  }
  return all;
}

// A channel is cut into blocks by number, so a block is the same question for
// everyone and at any time, and going back up asks nothing again. Replies take
// numbers too, so a block has at most this many messages.

export const BLOCK = 50;
/** This many blocks are on screen at most. The far end goes when more come. */
export const MOST = 6;

export const blockOf = (line: number): number => Math.floor(line / BLOCK);
export const blockQuery = (block: number): Query => ({
  kind: 'message', limit: BLOCK, sort: [{ field: 'line' }],
  only: [{ field: 'line', is: 'at_least', value: block * BLOCK }, { field: 'line', is: 'below', value: (block + 1) * BLOCK }],
});
export const signsQuery = (block: number): Query => ({
  kind: 'reaction', limit: 1000, sort: [{ field: 'n' }],
  only: [{ field: 'n', is: 'at_least', value: block * BLOCK }, { field: 'n', is: 'below', value: (block + 1) * BLOCK }],
});
export const LAST: Query = { kind: 'message', limit: 1, sort: [{ field: 'line', down: true }], only: [{ field: 'line', is: 'there' }] };
/** The first message somebody has not read. Their own are never new to them. */
export const firstNew = (mark: number, me: string): Query => ({
  kind: 'message', limit: 1, sort: [{ field: 'line' }],
  only: [{ field: 'line', is: 'at_least', value: mark + 1 }, { field: 'from', is: 'not', value: me }, { field: 'gone', is: 'missing' }],
});
/** A thread, newest first, so the latest come first however long it is. */
/** Threads that somebody is in and where something was said after a number. */
export const newThreads = (after: number, me: string): Query => ({
  kind: 'message', limit: 50, sort: [{ field: 'last_n', down: true }], only: [{ field: 'last_n', is: 'at_least', value: after + 1 }, { field: 'people', is: 'has', value: me }],
});
export const repliesQuery = (root: string, limit: number): Query => ({
  kind: 'message', limit, sort: [{ field: 'spot', down: true }],
  only: [{ field: 'spot', is: 'at_least', value: `${root}/` }, { field: 'spot', is: 'below', value: `${root}0` }],
});
export const votesOf = (message: string): Query => ({ kind: 'vote', limit: 1000, only: [{ field: 'message', is: 'equal', value: message }] });

/** What somebody wrote and will send later. Only they see it. */
export interface Later {
  id: string;
  /** Null if it could not be sent then. */
  at: number | null;
  why: string | undefined;
  text: string;
  thread: string | undefined;
  answers: string | undefined;
  files: readonly string[];
  attached: readonly Attached[];
  through: string | undefined;
}
export const LATER: Query = { kind: 'later', limit: 100 };
export const readLater = ({ id, fields }: NodeRecord): Later => ({
  id, at: number(fields.at) ?? null, why: text(fields.why), text: text(fields.text) ?? '', thread: text(fields.thread), answers: text(fields.answers),
  files: texts(fields.files), attached: readAttached(fields.blobs, fields.attached), through: signedBy(fields),
});

export const PINNED: Query = { kind: 'message', limit: 50, sort: [{ field: 'pinned', down: true }], only: [{ field: 'pinned', is: 'there' }] };
/** Its first words, or what it is if there are none. */
export const inShort = ({ text: words, files, attached }: Pick<Said, 'text' | 'files' | 'attached'>): string => {
  if (words.trim()) return plain(words);
  const count = files.length + attached.length;
  return count === 1 && attached[0] ? attached[0].name : count === 1 ? 'A file' : `${count} files`;
};
/** Without the marks that are only there to be read by us. */
export const plain = (words: string): string => words.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/[*_`~#>]+/g, '').replace(/\s+/g, ' ').trim();

/** What a text leads to, for the cards under it: nodes, and paths in this very
 * organization. People and pictures are shown in the text already. */
export function linkedIn(words: string, origin: string): readonly string[] {
  const read = words.replace(/```[\s\S]*?(```|$)|`[^`\n]*`/g, ' ');
  const out: string[] = [];
  for (const [, mark, name = '', to = ''] of read.matchAll(/(!?)\[([^\]\n]*)\]\(\s*<?([^)\s>]+)>?[^)]*\)/g)) if (!mark && !name.startsWith('@')) out.push(to);
  for (const [to] of read.replace(/\]\([^)]*\)/g, ' ').matchAll(/https?:\/\/[^\s<>()]+[^\s<>().,;:!?]/g)) out.push(to);
  const known = out.flatMap((to) => {
    if (/^node:[a-z0-9_-]+$/.test(to)) return [to];
    if (!to.startsWith(`${origin}/`)) return [];
    const [, page, rest = ''] = /^\/([^/?#]+)\/?([^?#]*)/.exec(to.slice(origin.length)) ?? [];
    try {
      if (page === 'node' && /^[a-z0-9_-]+$/.test(rest)) return [`node:${rest}`];
      return page === 'at' && rest ? [`/${decodeURIComponent(rest)}`] : [];
    } catch {
      return [];
    }
  });
  return [...new Set(known)].slice(0, 3);
}
export const signsOf = (messages: readonly string[]): Query => ({ kind: 'reaction', limit: 1000, sort: [{ field: 'n' }], only: [{ field: 'message', is: 'one_of', value: [...messages] }] });

/** The blocks on screen. `end` goes along when somebody writes. */
export interface Stretch {
  from: number;
  to: number | 'end';
}
export const lastBlock = (stretch: Stretch, last: number): number => (stretch.to === 'end' ? Math.max(stretch.from, blockOf(last)) : stretch.to);

/** Where to begin: around a message, or at the end. */
export function startAt(where: number | 'end', last: number): Stretch {
  if (where === 'end' || blockOf(where) + 1 >= blockOf(last)) return { from: Math.max(0, blockOf(where === 'end' ? last : where) - 1), to: 'end' };
  return { from: Math.max(0, blockOf(where) - 1), to: blockOf(where) + 1 };
}
export function older(stretch: Stretch, last: number): Stretch {
  if (stretch.from === 0) return stretch;
  const from = stretch.from - 1;
  const to = lastBlock(stretch, last);
  return { from, to: to - from + 1 > MOST ? from + MOST - 1 : stretch.to };
}
export function newer(stretch: Stretch, last: number): Stretch {
  if (stretch.to === 'end') return stretch;
  const to = stretch.to + 1;
  return { from: Math.max(stretch.from, to - MOST + 1), to: to >= blockOf(last) ? 'end' : to };
}
/** Lets go of the oldest when hundreds arrive while somebody sits at the end. */
export function kept(stretch: Stretch, last: number): Stretch {
  const from = blockOf(last) - MOST + 1;
  return stretch.to === 'end' && stretch.from < from ? { ...stretch, from } : stretch;
}
export const blocksIn = (stretch: Stretch, last: number): readonly number[] => Array.from({ length: lastBlock(stretch, last) - stretch.from + 1 }, (_, i) => stretch.from + i);

// The list of the Chat app: which conversations there are, in which order, and
// which of them is next. It draws nothing and asks nothing.

import type { Entry, NodeRecord, Status } from '@node-black/client';

/** One channel, or one conversation between a few people. */
export interface Talk {
  id: string;
  node: Entry;
  direct: boolean;
  /** What it is called for whoever looks: a conversation has the names of the
   * others. */
  name: string;
  /** The same, with its folder where another one has this name: `launch / chat`.
   * For where no heading says which folder it is in. */
  full: string;
  /** Everyone else in a conversation. */
  people: readonly string[];
  topic: string;
  /** The folder it is in, which works like a server. */
  server: { ref: string; name: string } | undefined;
  section: string;
  /** The place an Admin gave it. The ones without come after, by name. */
  position: number;
  /** The channel of the folder itself. It comes first. */
  main: boolean;
  unread: number;
  /** How many of them mean this person: a mention, or anything said to them
   * alone. */
  calls: number;
  /** They said that they want to hear nothing of it. */
  quiet: boolean;
  /** When something last happened in it. */
  at: number;
  /** The driver has said what is new in it. */
  known: boolean;
}

const stat = (status: Status | undefined, id: string): number => status?.stats.find((one) => one.id === id)?.count ?? 0;

/** What is new, from what the driver says. Nothing is, where somebody wants to
 * hear nothing. */
export function newIn(status: Status | undefined, direct: boolean): { unread: number; calls: number; quiet: boolean } {
  if (stat(status, 'quiet') > 0) return { unread: 0, calls: 0, quiet: true };
  const [unread, mentions] = [stat(status, 'unread') + stat(status, 'threads'), stat(status, 'mentions')];
  return { unread, quiet: false, calls: direct ? Math.max(unread, mentions) : mentions };
}
export const isNew = (one: Pick<Talk, 'unread' | 'calls'>): boolean => one.unread > 0 || one.calls > 0;
/** How soon somebody should see it: said to them alone, a mention, something
 * new, or nothing. */
export const rankOf = (one: Pick<Talk, 'unread' | 'calls' | 'direct'>): number => (one.calls > 0 ? (one.direct ? 0 : 1) : isNew(one) ? 2 : 3);
const NOTHING = 3;

/** Everyone else in a conversation. */
export const othersIn = (about: NodeRecord | undefined, me: string): string[] => (Array.isArray(about?.fields.people) ? about.fields.people.map(String) : []).filter((id) => id !== me);
/** What that makes it. Nobody else in it: notes to oneself. */
export const calledAfter = (people: readonly string[], me: string, nameOf: (id: string) => string): string => (people.length > 0 ? people.map(nameOf).join(', ') : nameOf(me));

/** Puts together what is known about one. `names` turns IDs into names. */
export function talkOf(node: Entry, about: NodeRecord | undefined, status: Status | undefined, me: string, nameOf: (id: string) => string): Talk {
  const direct = node.kind === 'direct';
  const fields = about?.fields ?? {};
  const people = othersIn(about, me);
  const folder = node.above.at(-1);
  // Not known yet: what the node says.
  const name = direct && about ? calledAfter(people, me, nameOf) : node.name;
  return {
    id: node.ref.replace(/^node:/, ''), node, direct, people, name, full: name,
    topic: String(fields.topic ?? ''), section: String(fields.section ?? ''), position: typeof fields.position === 'number' ? fields.position : Number.MAX_SAFE_INTEGER, main: fields.main === true,
    server: !direct && folder ? { ref: folder.ref, name: folder.name } : undefined,
    ...newIn(status, direct), at: node.changed ?? 0, known: status !== undefined,
  };
}

/** Many folders have a channel called `chat`, so those say which it is. */
export function inFull(all: readonly Talk[]): Talk[] {
  const known = new Map<string, number>();
  for (const one of all) if (!one.direct) known.set(one.name, (known.get(one.name) ?? 0) + 1);
  return all.map((one) => (!one.direct && one.server && (known.get(one.name) ?? 0) > 1 ? { ...one, full: `${one.server.name} / ${one.name}` } : one));
}

const byName = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });

/** The channels of one folder: its own first, then in the order an Admin gave
 * them. Sections come in the order of their first channel, after the channels
 * that have none. */
function inServer(all: readonly Talk[]): Talk[] {
  const sorted = [...all].sort((a, b) => Number(b.main) - Number(a.main) || a.position - b.position || byName.compare(a.name, b.name));
  const sections = [...new Set(sorted.map((one) => one.section))].sort((a, b) => Number(a !== '') - Number(b !== ''));
  return sections.flatMap((section) => sorted.filter((one) => one.section === section));
}

export const NEW = 'New';
export const PEOPLE = 'People';

export interface Listed {
  talk: Talk;
  /** The heading it stands under. */
  under: string;
}

/** Every conversation once: what is new, then people, then each folder.
 * `open` keeps the rank it had when somebody opened it, until they open
 * another, so nothing moves away while they read. */
export function listOf(all: readonly Talk[], open?: { id: string; rank: number }): Listed[] {
  const rank = ({ talk }: Listed) => (talk.id === open?.id ? open.rank : rankOf(talk));
  const servers = new Map<string, { name: string; path: string; talks: Talk[] }>();
  for (const one of all) {
    if (one.direct) continue;
    const key = one.server?.ref ?? '';
    const had = servers.get(key) ?? { name: one.server?.name ?? 'Shared with me', path: one.node.above.map((each) => each.name).join('/'), talks: [] };
    had.talks.push(one);
    servers.set(key, had);
  }
  const people = all.filter((one) => one.direct).sort((a, b) => b.at - a.at || byName.compare(a.name, b.name));
  const folders = [...servers.values()].sort((a, b) => byName.compare(a.name, b.name) || byName.compare(a.path, b.path));
  // Two folders can have the same name. Then the one above says which it is.
  const heads = folders.map(({ name, path }) => (folders.filter((one) => one.name === name).length > 1 ? path.split('/').slice(-2).join('/') : name));
  const rest = [
    ...people.map((talk) => ({ talk, under: PEOPLE })),
    ...folders.flatMap(({ talks }, i) => inServer(talks).map((talk) => ({ talk, under: talk.section ? `${talk.section} in ${heads[i]}` : (heads[i] ?? '') }))),
  ];
  // Where the rank is the same, they stay in the order that people know.
  const news = rest.filter((one) => rank(one) < NOTHING).sort((a, b) => rank(a) - rank(b));
  return [...news.map(({ talk }) => ({ talk, under: NEW })), ...rest.filter((one) => rank(one) === NOTHING)];
}

/** The one after or before, around the end. With `fresh` only what is new. */
export function nextTo(list: readonly Listed[], at: string | undefined, step: 1 | -1, fresh: boolean): Talk | undefined {
  const here = list.findIndex(({ talk }) => talk.id === at);
  for (let i = 1; i <= list.length; i++) {
    const start = here < 0 ? (step > 0 ? -1 : list.length) : here;
    const one = list[(start + step * i + list.length * 2) % list.length]?.talk;
    if (one && one.id !== at && (!fresh || isNew(one))) return one;
  }
  return undefined;
}

/** A conversation with exactly these people, if there is one. */
export const withPeople = (all: readonly Talk[], people: readonly string[]): Talk | undefined =>
  all.find((one) => one.direct && one.people.length === people.length && people.every((id) => one.people.includes(id)));

/** What to change so that a channel stands one place higher or lower among those
 * it stands with. Only the ones whose number has to be another. */
export function moved(all: readonly Talk[], talk: Talk, step: 1 | -1): { talk: Talk; position: number }[] {
  const beside = inServer(all.filter((one) => !one.direct && !one.main && one.server?.ref === talk.server?.ref && one.section === talk.section));
  const at = beside.findIndex((one) => one.id === talk.id);
  const other = beside[at + step];
  if (at < 0 || !other) return [];
  beside[at] = other;
  beside[at + step] = talk;
  return beside.flatMap((one, i) => (one.position === i + 1 ? [] : [{ talk: one, position: i + 1 }]));
}

/** The sections of a folder, in their order. */
export const sectionsOf = (all: readonly Talk[], server: string | undefined): string[] =>
  [...new Set(inServer(all.filter((one) => !one.direct && one.server?.ref === server)).map((one) => one.section))].filter(Boolean);

// What an answer will look like once a change went through. Screens show this
// right away, and the server's own answer takes its place.

import type { Access, Answer, Entry, Has, Input, Notice, OpId, Thread } from './generated.ts';
import { nodeOf } from './refs.ts';

/** Turns one answer into what it will be. Returns the same object if the change
 * has nothing to do with it. */
export type Guess = <O extends OpId>(op: O, input: Input<O>, answer: Answer<O>) => Answer<O>;

/** What a guess may look up. */
export interface Known {
  /** Turns a path into a ref, if it was seen before. */
  ref: (target: string) => string;
  entry: (target: string) => Entry | undefined;
  me: string;
  now: () => number;
}

type Page<T> = { items: T[]; next: string | null };
const isEntry = (one: unknown): one is Entry => typeof one === 'object' && one !== null && 'holds_nodes' in one && 'ref' in one;

/** The entries in an answer, wherever they are, changed by `change`. */
function entries(answer: unknown, change: (entry: Entry) => Entry | null): unknown {
  if (isEntry(answer)) return change(answer) ?? answer;
  if (typeof answer !== 'object' || answer === null) return answer;
  if ('items' in answer && Array.isArray(answer.items) && answer.items.some(isEntry)) {
    let same = true;
    const items = answer.items.flatMap((one: unknown) => {
      if (!isEntry(one)) return [one];
      const next = change(one);
      if (next !== one) same = false;
      return next ? [next] : [];
    });
    return same ? answer : { ...answer, items };
  }
  if ('entry' in answer && isEntry(answer.entry)) {
    const next = change(answer.entry);
    return next && next !== answer.entry ? { ...answer, entry: next } : answer;
  }
  return answer;
}

/** The same answer once there is something in a folder. */
const holdsNow = (answer: unknown, folder: string): unknown => entries(answer, (entry) => (entry.filled === false && entry.ref === `node:${folder}` ? { ...entry, filled: true } : entry));

/** Puts something new in the list of the folder it is in, so that it does not go
 * away between the server's answer and the next list. */
export function withNew<P extends { items: unknown[] }>(page: P, folder: string, entry: Entry): P {
  const parent = entry.above.at(-1);
  if (!parent || nodeOf(parent.ref) !== folder || entry.trashed || page.items.some((one) => isEntry(one) && one.ref === entry.ref)) return page;
  return { ...page, items: [...page.items, entry] };
}

const byName = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });

/** What a new node will be, if this device gave it its ID. */
export function newEntry({ in: into, id, name, kind, text }: Input<'create'>, known: Known): Entry | null {
  const to = known.ref(into);
  if (!id || !to.startsWith('node:')) return null;
  // The folder itself may never have been asked for, only what is in it.
  const folder = known.entry(to) ?? { ref: to as Entry['ref'], name: '', above: [], level: 'write' as const };
  const who = { user: { id: known.me, name: known.entry(known.me)?.name ?? '' }, through: null, really: null };
  const bytes = text === undefined || text === null ? null : new TextEncoder().encode(text).length;
  return {
    ref: `node:${id}`, name, kind: kind ?? 'file', above: [...folder.above, { ref: folder.ref, name: folder.name }], level: folder.level, holds_nodes: kind === 'folder', bytes, total: bytes,
    made: known.now(), changed: known.now(), changed_by: who, facts: {}, hash: null, inside: null, limited: false, link: null, look: null, filled: kind === 'folder' ? false : null, rev: 0, trashed: null, away: null,
  };
}

/** Answers about something that no server has heard of yet, such as a note that
 * was made without a connection. */
export function born<O extends OpId>(sent: Input<'create'>, op: O, input: Input<O>, known: Known): Answer<O> | undefined {
  const entry = newEntry(sent, known);
  const { ref } = input as { ref?: unknown };
  if (!entry || typeof ref !== 'string' || known.ref(ref) !== entry.ref) return undefined;
  const answers: { [Op in OpId]?: Answer<Op> } = {
    get: entry,
    read: { blob: null, bytes: entry.bytes, name: entry.name, rev: null, text: sent.text ?? '' },
    list: { items: [], next: null },
    history: { items: [], next: null },
    comments: { items: [], next: null },
    backlinks: { items: [], next: null },
  };
  return answers[op] as Answer<O> | undefined;
}

/** Null takes one away. */
const chosen = (now: Record<string, unknown>, next: Record<string, unknown>) => Object.fromEntries(Object.entries({ ...now, ...next }).filter(([, value]) => value !== null));

/** What we can tell without asking, for the operations of the core itself. For
 * an action of a driver, the screen brings its own guess. */
export function guessFor<C extends OpId>(change: C, sent: Input<C>, known: Known, request: string): Guess | undefined {
  const all = { op: change, input: sent } as { [O in OpId]: { op: O; input: Input<O> } }[OpId];
  const at = (target: string) => nodeOf(known.ref(target));
  /** For a guess that looks at one or two operations and leaves the rest. */
  const only = (does: (op: OpId, input: Record<string, unknown>, answer: unknown) => unknown): Guess =>
    ((op: OpId, input: Record<string, unknown>, answer: unknown) => does(op, input, answer)) as unknown as Guess;

  switch (all.op) {
    case 'create': {
      const sent = all.input;
      return only((op, input, was) => {
        const answer = holdsNow(was, at(sent.in));
        if (op !== 'list' && op !== 'find') return answer;
        const entry = newEntry(sent, known);
        const page = answer as Page<Entry>;
        const fits = op === 'list' ? at(String(input.ref)) === at(sent.in) : !input.shape && (!input.kind || input.kind === entry?.kind) && !input.under;
        if (!entry || !fits || page.items.some((one) => one.ref === entry.ref)) return answer;
        return { ...page, items: [...page.items, entry].sort((a, b) => byName.compare(a.name, b.name)) };
      });
    }
    case 'move': {
      const { ref, to, name } = all.input;
      const id = at(ref);
      const into = to ? at(to) : undefined;
      const moved = known.entry(ref);
      const folder = to ? known.entry(to) : undefined;
      const from = moved?.above.at(-1);
      const leaves = into !== undefined && from !== undefined && nodeOf(from.ref) !== into;
      return only((op, input, answer) => {
        const next = entries(leaves ? holdsNow(answer, into) : answer, (entry) => {
          if (nodeOf(entry.ref) === id && entry.ref === `node:${id}`) {
            if (leaves && op === 'list' && at(String(input.ref)) === nodeOf(from.ref)) return null;
            return { ...entry, name: name ?? entry.name, above: leaves && folder ? [...folder.above, { ref: folder.ref, name: folder.name }] : entry.above };
          }
          // The names on the way to what is inside it.
          return name && entry.above.some((one) => nodeOf(one.ref) === id) ? { ...entry, above: entry.above.map((one) => (nodeOf(one.ref) === id ? { ...one, name } : one)) } : entry;
        });
        if (!(leaves && moved && op === 'list' && at(String(input.ref)) === into)) return next;
        const page = next as Page<Entry>;
        if (page.items.some((one) => one.ref === moved.ref)) return next;
        const arrived = { ...moved, name: name ?? moved.name, above: folder ? [...folder.above, { ref: folder.ref, name: folder.name }] : moved.above };
        return { ...page, items: [...page.items, arrived].sort((a, b) => byName.compare(a.name, b.name)) };
      });
    }
    case 'customize': {
      const { ref, color, emoji, picture } = all.input;
      // Until the server has it, nobody gets it from there. Whoever asked too early would
      // take it for a picture that is gone.
      if (picture) return undefined;
      const id = at(ref);
      return only((_, __, answer) => entries(answer, (entry) => {
        if (entry.ref !== `node:${id}` || entry.level === null) return entry;
        const look = { color: null, emoji: null, picture: null, ...entry.look };
        if (color) look.color = color.saturation > 0 ? color : null;
        if (typeof emoji === 'string') Object.assign(look, { emoji: emoji || null, ...(emoji && { picture: null }) });
        if (picture === '') look.picture = null;
        return { ...entry, look: look.color || look.emoji || look.picture ? look : null };
      }));
    }
    case 'trash': {
      const id = at(all.input.ref);
      return only((op, _, answer) => (op === 'list' || op === 'find' || op === 'search' || op === 'shared' ? entries(answer, (entry) => (nodeOf(entry.ref) === id || entry.above.some((one) => nodeOf(one.ref) === id) ? null : entry)) : answer));
    }
    case 'restore':
    case 'delete': {
      const id = at(all.input.ref);
      return only((op, _, answer) => (op === 'list_trash' ? entries(answer, (entry) => (nodeOf(entry.ref) === id ? null : entry)) : answer));
    }
    case 'write': {
      const { ref, text } = all.input;
      if (text === undefined || text === null) return undefined;
      return only((op, input, answer) => (op === 'read' && !input.rev && known.ref(String(input.ref)) === known.ref(ref) ? { ...(answer as Answer<'read'>), text } : answer));
    }
    case 'share':
    case 'unshare': {
      const { ref, user } = all.input;
      const given = all.op === 'share' ? { level: all.input.level, only_here: all.input.only_here ?? false, until: all.input.until ?? null } : null;
      const rank = { read: 0, write: 1, admin: 2 };
      return only((op, input, answer) => {
        if (op !== 'get_access' || at(String(input.ref)) !== at(ref)) return answer;
        const access = answer as Access;
        const had = access.users.find((one) => one.user.id === user);
        const above = had?.above ?? access.kept_out.find((one) => one.user.id === user)?.above ?? null;
        const rest = access.users.filter((one) => one.user.id !== user);
        const best = given && (!had?.above || rank[given.level] >= rank[had.above.share.level]) ? given.level : had?.above?.share.level;
        if (!given && !had?.above) return { ...access, users: rest };
        const name = had?.user ?? access.kept_out.find((one) => one.user.id === user)?.user ?? access.asked.find((one) => one.user.id === user)?.user ?? { id: user, name: known.entry(user)?.name ?? user, avatar: false };
        const now: Has = { user: name, level: best ?? 'read', owner: had?.owner ?? false, here: given, above, connects: had?.connects ?? [] };
        return {
          ...access,
          users: had ? access.users.map((one) => (one === had ? now : one)) : [...rest, now],
          kept_out: access.kept_out.filter((one) => one.user.id !== user),
          asked: access.asked.filter((one) => one.user.id !== user),
        };
      });
    }
    case 'limit': {
      const { ref, on } = all.input;
      return only((op, input, answer) => {
        if (op !== 'get_access' || at(String(input.ref)) !== at(ref)) return answer;
        const access = answer as Access;
        if (access.limited === on) return answer;
        if (!on) return { ...access, limited: false, users: [...access.users, ...access.kept_out], kept_out: [] };
        const out = access.users.filter((one) => !one.here && !one.owner && one.level !== 'admin');
        return { ...access, limited: true, users: access.users.filter((one) => !out.includes(one)), kept_out: out };
      });
    }
    case 'refuse_access': {
      const { ref, user } = all.input;
      return only((op, input, answer) => (op === 'get_access' && at(String(input.ref)) === at(ref) ? { ...(answer as Access), asked: (answer as Access).asked.filter((one) => one.user.id !== user) } : answer));
    }
    case 'comment': {
      const { ref, text, thread, place } = all.input;
      // Several comments may be waiting offline. Each needs a stable key
      // while the server's thread and remark IDs are still unknown.
      const id = `pending-${request}`;
      const remark = { id, who: { user: { id: known.me, name: known.entry(known.me)?.name ?? '' }, through: null, really: null }, at: known.now(), edited: null, text, cannot_open: [], reactions: [] };
      return only((op, input, answer) => {
        if (op !== 'comments' || at(String(input.ref)) !== at(ref)) return answer;
        const page = answer as Page<Thread>;
        if (thread) return { ...page, items: page.items.map((one) => (one.id === thread ? { ...one, remarks: [...one.remarks, remark] } : one)) };
        const fresh: Thread = { id, ref: known.ref(ref) as Thread['ref'], place: place ?? null, passage: null, rev: null, remarks: [remark], resolved: null };
        return { ...page, items: [...page.items, fresh] };
      });
    }
    case 'resolve': {
      const { thread, on } = all.input;
      if (!on) return undefined;
      return only((op, input, answer) => (op === 'comments' && !input.resolved ? { ...(answer as Page<Thread>), items: (answer as Page<Thread>).items.filter((one) => one.id !== thread) } : answer));
    }
    case 'see_notices': {
      const { ids, kinds } = all.input;
      const seen = (one: Notice) => ((!ids || ids.includes(one.id)) && (!kinds || kinds.includes(one.kind ?? '')) ? { ...one, seen: true } : one);
      return only((op, _, answer) => {
        if (op === 'notices') return { ...(answer as Page<Notice>), items: (answer as Page<Notice>).items.map(seen) };
        if (op !== 'me') return answer;
        // How many there are of some kinds, only the server knows.
        const { unseen } = answer as Answer<'me'>;
        return { ...(answer as Answer<'me'>), unseen: ids ? Math.max(0, unseen - ids.length) : kinds ? unseen : 0 };
      });
    }
    case 'set_choices': {
      const { values } = all.input;
      return only((op, _, answer) => {
        if (op !== 'get_choices') return answer;
        const now = answer as Answer<'get_choices'>;
        return { ...now, values: chosen(now.values, values) };
      });
    }
    case 'set_defaults': {
      const { values } = all.input;
      return only((op, _, answer) => (op === 'get_choices' ? { ...(answer as Answer<'get_choices'>), defaults: chosen((answer as Answer<'get_choices'>).defaults, values) } : answer));
    }
    default:
      return undefined;
  }
}

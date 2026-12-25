// What people do with conversations. It shows at once, and can be taken back.

import { type Client, type Guess, type NodeRecord, nodeOf, type Query } from '@node-black/client';
import { count, say } from '@node-black/ui';
import type { Talk } from './model.ts';
import { passes } from './views.ts';

type Fields = Record<string, unknown>;
/** What a conversation will look like, or its messages. */
type Change = (fields: Fields) => Fields;

const with_ = (all: unknown, one: string): string[] => [...new Set([...(Array.isArray(all) ? (all as string[]) : []), one])].sort();
const without = (all: unknown, ...some: string[]): string[] | null => {
  const left = (Array.isArray(all) ? (all as string[]) : []).filter((one) => !some.includes(one));
  return left.length > 0 ? left : null;
};
/** Out of every folder it could be in, and into this one. Sent copies stay. */
const into = (folder: string): Change => (fields) => ({
  ...fields,
  folders: with_((Array.isArray(fields.folders) ? (fields.folders as string[]) : []).filter((one) => one === 'sent'), folder),
  ...('inbox' in fields && folder !== 'inbox' && { inbox: null, waiting: null, snoozed: null }),
  ...(folder === 'inbox' && 'count' in fields && { inbox: fields.at }),
});

/** Changes the answers on screen the way the server will. A conversation that
 * no longer belongs in a list leaves it. */
export function guessFor(talks: readonly Talk[], change: Change, only?: string): Guess {
  const threads = new Map(talks.map((one) => [one.key, one]));
  const guess = (op: string, input: { ref?: string; query?: Query }, answer: unknown): unknown => {
    if (op !== 'query' || !input.ref || !input.query) return answer;
    const { kind, only: tests } = input.query;
    if (kind !== 'thread' && kind !== 'message') return answer;
    const ref = `node:${nodeOf(input.ref)}`;
    const page = answer as { items: NodeRecord[] };
    let same = true;
    const items = page.items.flatMap((one) => {
      const thread = kind === 'thread' ? one.id : String(one.fields.thread);
      if (!threads.has(`${ref}#${thread}`) || (kind === 'message' && only !== undefined && one.id !== only)) return [one];
      same = false;
      const fields = change(one.fields as Fields);
      return passes(tests ?? [], fields) ? [{ ...one, fields }] : [];
    });
    return same ? answer : { ...page, items };
  };
  return guess as unknown as Guess;
}

/** How each action looks before the server has answered. */
const LOOKS: Record<string, (input: Fields) => Change> = {
  archive: () => into('archive'),
  mute: () => (fields) => ({ ...into('archive')(fields), ...('count' in fields && { muted: true }) }),
  to_inbox: () => into('inbox'),
  trash: () => (fields) => ({ ...into('trash')(fields), folders: ['trash'] }),
  spam: () => (fields) => ({ ...into('spam')(fields), folders: ['spam'] }),
  move: (input) => into(String(input.folder)),
  read: () => (fields) => ({ ...fields, unread: null }),
  unread: () => (fields) => ('count' in fields ? { ...fields, unread: Math.max(1, Number(fields.unread ?? 0)) } : fields),
  star: () => (fields) => ('count' in fields ? { ...fields, starred: fields.at } : fields),
  unstar: () => (fields) => ({ ...fields, starred: null }),
  snooze: (input) => (fields) => ('count' in fields ? { ...fields, inbox: null, waiting: null, snoozed: input.until } : fields),
  bring_back: () => (fields) => ('count' in fields ? { ...fields, inbox: fields.at, snoozed: null } : fields),
  assign: (input) => (fields) => ('count' in fields ? { ...fields, assigned: input.who ?? null } : fields),
  label: (input) => (fields) => {
    const left = without(fields.labels, ...((input.remove as string[] | undefined) ?? [])) ?? [];
    const labels = ((input.add as string[] | undefined) ?? []).reduce<string[]>((all, one) => with_(all, one), left);
    return { ...fields, labels: labels.length > 0 ? labels : null };
  },
};

export interface Sorting {
  action: string;
  input?: Fields;
  /** Only one message of the conversation. */
  only?: string;
  /** What to say, for one and for several: `Archived`. */
  says: string;
}

/** Does one thing with some conversations, in as many inboxes as they are in. */
export function sort(client: Client, talks: readonly Talk[], { action, input = {}, only, says }: Sorting, silent = false): void {
  const look = LOOKS[action]?.(input);
  const inboxes = [...new Set(talks.map((one) => one.inbox.ref))];
  const undos = inboxes.flatMap((ref) => {
    const some = talks.filter((one) => one.inbox.ref === ref);
    const [first, ...rest] = some;
    if (!first) return [];
    const it = client.do('call', {
      ref: first.inbox.ref, action, on: first.id,
      input: { ...input, ...(rest.length > 0 && { also: rest.map((one) => one.id) }), ...(only !== undefined && { only }) },
    }, { waits: true, guess: look && guessFor(some, look, only) });
    return [it.undo];
  });
  if (silent) return;
  const [one] = talks;
  say(talks.length === 1 && one ? `${says}: ${one.subject}` : `${says}: ${count(talks.length, 'conversation')}`, () => { for (const undo of undos) undo(); });
}

/** The answer, or `null` as soon as it has to wait for a connection. */
export function orWaits<T>(client: Client, done: Promise<T>): Promise<T | null> {
  const { online } = client.wire;
  if (!online.get()) return Promise.resolve(null);
  return new Promise((resolve, reject) => {
    const stop = online.subscribe(() => { if (!online.get()) { stop(); resolve(null); } });
    done.then((answer) => { stop(); resolve(answer); }, (e: Error) => { stop(); reject(e); });
  });
}

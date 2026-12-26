// Everything somebody does in a channel. It shows at once, and the answer of the
// server takes its place.

import { type Client, type Guess, type NodeRecord, type Query, refToRecord, useClient, useSignals } from '@node-black/client';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { Said } from './model.ts';

type Change = (kind: string, query: Query | undefined, items: readonly NodeRecord[]) => readonly NodeRecord[];

/** Changes records in every answer about a channel. */
const about = (ref: string, change: Change): Guess => ((op: string, input: { ref?: string; query?: Query }, answer: { items?: NodeRecord[]; record?: NodeRecord }) => {
  if (op === 'query' && input.ref === ref && answer.items) {
    const items = change(input.query?.kind ?? '', input.query, answer.items);
    return items === answer.items ? answer : { ...answer, items };
  }
  if (op === 'get_record' && input.ref?.startsWith(`${ref}#`) && answer.record) {
    const [record = answer.record] = change(answer.record.kind, undefined, [answer.record]);
    return record === answer.record ? answer : { ...answer, record };
  }
  return answer;
}) as unknown as Guess;

const patch = (ref: string, id: string, fields: Record<string, unknown>): Guess => about(ref, (kind, _, items) => (kind === 'message' && items.some((one) => one.id === id)
  ? items.map((one) => (one.id === id ? { ...one, fields: { ...one.fields, ...fields } } : one)) : items));

/** Whether a question would find a reaction to this message. Only the two ways
 * that `model.ts` asks for reactions. */
const asksFor = (query: Query | undefined, message: Said): boolean => (query?.only ?? []).every((test) => {
  if (!('field' in test)) return false;
  const { field, is, value } = test;
  if (field === 'message') return Array.isArray(value) && value.includes(message.id);
  return field === 'n' && typeof value === 'number' && (is === 'at_least' ? message.n >= value : message.n < value);
});

const call = (client: Client, ref: string, action: string, on: string | null, input: Record<string, unknown>, guess?: Guess, quiet = false) =>
  client.do('call', { ref, action, on, input }, { waits: true, guess, quiet });

export const edit = (client: Client, ref: string, message: Said, text: string) => call(client, ref, 'edit', message.id, { text }, patch(ref, message.id, { text, edited: client.now() }));
export const remove = (client: Client, ref: string, message: Said) => call(client, ref, 'delete', message.id, {}, patch(ref, message.id, { text: '', gone: client.now(), gone_by: client.me }));
export const topic = (client: Client, ref: string, input: Record<string, unknown>) => call(client, ref, 'topic', null, input, about(ref, (kind, _, items) => (kind === 'about' ? items.map((one) => ({ ...one, fields: { ...one.fields, ...input } })) : items)));

export function react(client: Client, ref: string, message: Said, sign: string, on: boolean) {
  const { me } = client;
  const id = `${message.id}.${me}.guess-${sign}`;
  const mine = (one: NodeRecord) => one.fields.message === message.id && one.fields.user === me && one.fields.emoji === sign;
  return call(client, ref, 'react', message.id, { emoji: sign, on }, about(ref, (kind, query, items) => {
    if (kind !== 'reaction' || !asksFor(query, message) || items.some(mine) === on) return items;
    return on ? [...items, { kind, id, fields: { message: message.id, n: message.n, user: me, emoji: sign, at: client.now() } }] : items.filter((one) => !mine(one));
  }));
}

export const pin = (client: Client, ref: string, message: Said, on: boolean) => call(client, ref, 'pin', message.id, { on }, patch(ref, message.id, on ? { pinned: client.now(), pinned_by: client.me } : { pinned: null, pinned_by: null }));

/** Picks answers of a poll, by their place. */
export function vote(client: Client, ref: string, message: Said, picks: readonly number[]) {
  const { me } = client;
  const id = `${message.id}.${me}`;
  return call(client, ref, 'vote', message.id, { picks }, about(ref, (kind, query, items) => {
    if (kind !== 'vote' || !(query?.only ?? []).some((test) => 'field' in test && test.value === message.id)) return items;
    const others = items.filter((one) => one.id !== id);
    return picks.length === 0 ? others : [...others, { kind, id, fields: { message: message.id, n: message.n, user: me, picks } }];
  }));
}
export const closePoll = (client: Client, ref: string, message: Said) => call(client, ref, 'close', message.id, {}, patch(ref, message.id, { closed: client.now(), until: null }));
/** Tells them of it again at a moment. */
export const remind = (client: Client, ref: string, message: Said, at: number) => call(client, ref, 'save', message.id, { remind: at });
export const cancelLater = (client: Client, ref: string, id: string) => call(client, ref, 'cancel', id, {}, about(ref, (kind, _, items) => (kind === 'later' ? items.filter((one) => one.id !== id) : items)));

/** Follows a thread, or leaves it. */
export const follow = (client: Client, ref: string, message: Said, on: boolean) => call(client, ref, 'follow', message.id, { on });
/** Everything in it, in threads as well. */
export function readAll(client: Client, ref: string) {
  call(client, ref, 'read', null, {});
  return call(client, ref, 'read', null, { threads: true });
}
export const hear = (client: Client, ref: string, notices: string) => call(client, ref, 'hear', null, { notices });
/** What was read and not said yet, for each channel that is on screen. */
const waiting = new Set<{ ref: string; drop: () => void }>();
export function markUnread(client: Client, ref: string, message: Said) {
  // Otherwise that arrives after this, and takes it back.
  for (const one of waiting) if (one.ref === ref) one.drop();
  return call(client, ref, 'unread', message.id, {});
}

/** Says how far somebody has read. Whatever is newer in the next moment goes with
 * it, because every mark is written to the disk of the server. */
export function useReading(ref: string, thread?: string): (n: number) => void {
  const client = useClient();
  const state = useRef<{ to: number; sent: number; timer: ReturnType<typeof setTimeout> | undefined }>({ to: 0, sent: 0, timer: undefined });
  const send = useCallback(() => {
    const now = state.current;
    clearTimeout(now.timer);
    now.timer = undefined;
    if (now.to <= now.sent) return;
    now.sent = now.to;
    const what = thread ?? 'channel';
    const mark: Guess = about(ref, (kind, _, items) => (kind === 'read' ? items.map((one) => (one.id === what ? { ...one, fields: { ...one.fields, n: Math.max(Number(one.fields.n ?? 0), now.sent) } } : one)) : items));
    // Not worth a word if it goes wrong. The next one says it again.
    call(client, ref, 'read', null, { to: now.to, ...(thread && { thread }) }, mark, true);
  }, [client, ref, thread]);
  // Leaving is when it matters most.
  useEffect(() => {
    const one = {
      ref,
      drop: () => {
        const now = state.current;
        clearTimeout(now.timer);
        now.timer = undefined;
        now.sent = now.to;
      },
    };
    waiting.add(one);
    return () => {
      waiting.delete(one);
      send();
    };
  }, [ref, send]);
  return useCallback((n) => {
    const now = state.current;
    if (n <= now.to) return;
    now.to = n;
    now.timer ??= setTimeout(send, 800);
  }, [send]);
}

const LASTS = 5000;
/** Who is writing right now, here or in one thread, and what says that you are. */
export function useTyping(ref: string, thread?: string): { typing: readonly string[]; tell: () => void; wrote: (who: string) => void } {
  const { me } = useClient();
  const [all, setAll] = useState<ReadonlyMap<string, number>>(new Map());
  const say = useSignals(ref, ({ who, message, values }) => {
    const user = who.user?.id;
    if (message !== 'typing' || !user || user === me || (values.thread ?? undefined) !== thread) return;
    setAll((now) => new Map(now).set(user, Date.now() + LASTS));
  });
  useEffect(() => {
    if (all.size === 0) return;
    const timer = setTimeout(() => setAll((now) => new Map([...now].filter(([, until]) => until > Date.now()))), Math.max(50, Math.min(...all.values()) - Date.now()));
    return () => clearTimeout(timer);
  }, [all]);
  return {
    typing: useMemo(() => [...all.keys()], [all]),
    tell: useCallback(() => say('typing', thread ? { thread } : {}), [say, thread]),
    // Their message is here, so they are done.
    wrote: useCallback((who) => setAll((now) => (now.has(who) ? new Map([...now].filter(([one]) => one !== who)) : now)), []),
  };
}

/** The bar becomes another one when somebody begins to change a message, and again
 * when they are done. The cursor goes along. */
export function useBackInBar(bar: { readonly current: { focus: () => void } | null }, editing: Said | null): void {
  const was = useRef(editing);
  useEffect(() => {
    if (was.current === editing) return;
    was.current = editing;
    bar.current?.focus();
  }, [bar, editing]);
}

const drafts = new Map<string, string>();
/** What somebody has not sent yet. It is on every device of theirs, and right
 * away when they come back on this one. Null while it is not known. */
export function useDraft(ref: string, thread?: string): { start: string | null; keep: (text: string) => void } {
  const client = useClient();
  const what = thread ?? 'channel';
  const key = `${client.me} ${ref} ${what}`;
  const [start, setStart] = useState<string | null>(() => drafts.get(key) ?? null);
  const wait = useRef<{ timer: ReturnType<typeof setTimeout> | undefined; saved: string }>({ timer: undefined, saved: '' });
  useEffect(() => {
    if (start !== null) return;
    client.ask('get_record', { ref: refToRecord(ref, 'draft', what) }).then(({ record }) => String(record.fields.text ?? ''), () => '').then((text) => {
      wait.current.saved = text;
      setStart((now) => now ?? text);
    });
  }, [client, ref, what, start]);
  const save = useCallback(() => {
    const now = wait.current;
    clearTimeout(now.timer);
    now.timer = undefined;
    const text = drafts.get(key);
    if (text === undefined || text === now.saved) return;
    now.saved = text;
    call(client, ref, 'draft', null, { text, ...(thread && { thread }) }, undefined, true);
  }, [client, ref, thread, key]);
  useEffect(() => save, [save]);
  return {
    start,
    keep: useCallback((text) => {
      drafts.set(key, text);
      const now = wait.current;
      clearTimeout(now.timer);
      // Sent, so nothing is left. Otherwise when they pause for a while.
      now.timer = setTimeout(save, text === '' ? 0 : 2500);
    }, [key, save]),
  };
}

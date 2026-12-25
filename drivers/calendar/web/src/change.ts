// Changing events. What somebody does shows at once, and is taken back if the
// server says no.

import type { Client, Guess } from '@node-black/client';
import { openMenu, say } from '@node-black/ui';
import { CalendarRange, Repeat2, SquareCheck } from 'lucide-react';
import { DAY, fromDate, toDate, type ZoneClock } from './days.ts';
import type { Placed, Seen, Which } from './events.ts';
import type { Times } from './grid/drag.ts';
import type { AnswerTo, Guest } from './types.ts';

/** Changes every answer of one calendar that lists events. */
export const guessLook = (ref: string, change: (events: readonly Seen[]) => readonly Seen[]): Guess => (op, input, answer) => {
  if (op !== 'call' || !('action' in input) || input.action !== 'look' || input.ref !== ref) return answer;
  const { reply } = answer as { reply: { events?: Seen[] } };
  return reply?.events ? { ...answer, reply: { ...reply, events: change(reply.events) } } : answer;
};

const line = (id: string): string => id.split('_from_')[0] ?? id;

/** Which times of a series an edit is about. */
const meant = (one: Seen, which: Which) => (other: Seen): boolean => {
  if (which === 'one' || !one.key) return other.id === one.id && other.key === one.key;
  return line(other.id) === line(one.id) && (which === 'all' || (other.key ?? '') >= one.key);
};

/** What an answer will look like once something moved. */
export const moved = (one: Seen, times: { start: number | string; end: number | string }, which: Which) => (events: readonly Seen[]): readonly Seen[] => {
  const on = meant(one, which);
  const shift = (was: number | string, from: number | string, to: number | string): number | string => {
    if (typeof was === 'number' && typeof from === 'number' && typeof to === 'number') return was + to - from;
    if (typeof was === 'string' && typeof from === 'string' && typeof to === 'string') return toDate(fromDate(was) + fromDate(to) - fromDate(from));
    return to;
  };
  return events.map((other) => (on(other) ? { ...other, start: shift(other.start, one.start, times.start), end: shift(other.end, one.end, times.end) } : other));
};

/** Times on somebody's clock, the way an action takes them. */
export function asInput({ from, to, days }: Times, zone: ZoneClock): { start: string; end: string } {
  if (days) return { start: toDate(Math.floor(from / DAY)), end: toDate(Math.ceil(to / DAY) - 1) };
  return { start: new Date(zone.toMoment(from)).toISOString(), end: new Date(zone.toMoment(to)).toISOString() };
}
const asSeen = ({ from, to, days }: Times, zone: ZoneClock): { start: number | string; end: number | string } =>
  days ? { start: toDate(Math.floor(from / DAY)), end: toDate(Math.ceil(to / DAY) - 1) } : { start: zone.toMoment(from), end: zone.toMoment(to) };

/** Asks how much of a series somebody means, right where they are. Anything that
 * does not repeat goes on at once. */
export function whichOf(one: Placed, at: { x: number; y: number }, does: (which: Which) => void, onClose?: () => void): void {
  if (!one.seen.key) return does('one');
  let chosen = false;
  const pick = (which: Which) => () => {
    chosen = true;
    does(which);
  };
  openMenu({
    at, about: one.title, on: undefined,
    acts: [
      { id: 'which.one', label: 'Only this one', icon: SquareCheck, does: pick('one') },
      { id: 'which.later', label: 'This and later', icon: CalendarRange, does: pick('later') },
      { id: 'which.all', label: 'All of them', icon: Repeat2, does: pick('all') },
    ],
    onClose: () => {
      if (!chosen) onClose?.();
    },
  });
}

/** Events that are on their way, and the ID that each will have. Until then they
 * stand in the grid under a name of our own, which no server knows. */
const coming = new Map<string, Promise<string>>();
export const isComing = (one: Placed): boolean => coming.has(one.seen.id);
/** Does something with an event as soon as the server knows it. */
function once(one: Placed, does: (one: Placed) => void): boolean {
  const real = coming.get(one.seen.id);
  // If it was refused, it is gone already, and the app has said why.
  real?.then((id) => does({ ...one, seen: { ...one.seen, id } }), () => {});
  return real !== undefined;
}

const target = ({ seen }: Placed, which: Which) => ({ on: seen.id, input: seen.key ? { key: seen.key, which } : {} });

export function move(client: Client, one: Placed, times: Times, which: Which, zone: ZoneClock): void {
  if (once(one, (real) => move(client, real, times, which, zone))) return;
  const { on, input } = target(one, which);
  const it = client.do('call', { ref: one.calendar.ref, action: 'move', on, input: { ...input, ...asInput(times, zone) } }, {
    waits: true, guess: guessLook(one.calendar.ref, moved(one.seen, asSeen(times, zone), which)),
  });
  say(`${one.title} is moved`, it.undo);
}

export function remove(client: Client, one: Placed, which: Which): void {
  if (once(one, (real) => remove(client, real, which))) return;
  const on = meant(one.seen, which);
  const { on: id, input } = target(one, which);
  const it = client.do('call', { ref: one.calendar.ref, action: 'remove', on: id, input }, {
    waits: true, guess: guessLook(one.calendar.ref, (events) => events.filter((other) => !on(other))),
  });
  say(`${one.title} is removed`, it.undo);
}

export function change(client: Client, one: Placed, fields: Record<string, unknown>, which: Which): Promise<unknown> {
  const real = coming.get(one.seen.id);
  if (real) return real.then((id) => change(client, { ...one, seen: { ...one.seen, id } }, fields, which));
  const on = meant(one.seen, which);
  const { on: id, input } = target(one, which);
  const shown = Object.fromEntries(['title', 'place', 'color', 'busy', 'status', 'url'].filter((name) => name in fields).map((name) => [name, fields[name] ?? undefined]));
  const it = client.do('call', { ref: one.calendar.ref, action: 'change', on: id, input: { ...input, ...fields } }, {
    waits: true, quiet: true, guess: guessLook(one.calendar.ref, (events) => events.map((other) => (on(other) ? { ...other, ...shown } as Seen : other))),
  });
  return it.done.then(() => say(`${String(fields.title ?? one.title)} is changed`, it.undo));
}

export function answer(client: Client, one: Placed, said: 'yes' | 'maybe' | 'no', which: Which): void {
  const all = which !== 'one' || !one.seen.key;
  const on = meant(one.seen, all ? 'all' : 'one');
  client.do('call', { ref: one.calendar.ref, action: 'answer', on: one.seen.id, input: { answer: said, ...(all ? {} : { key: one.seen.key }) } }, {
    waits: true, guess: guessLook(one.calendar.ref, (events) => events.map((other) => (on(other) ? { ...other, answer: said } : other))),
  });
}

/** Changes the answer about one event, with its guests and notes. */
const guessOpen = (one: Placed, change: (guests: readonly Guest[]) => readonly Guest[]): Guess => (op, input, was) => {
  if (op !== 'call' || !('action' in input) || input.action !== 'open' || input.ref !== one.calendar.ref || input.on !== one.seen.id) return was;
  const { reply } = was as { reply: AnswerTo['open'] };
  return { ...was, reply: { ...reply, guests: change(reply.guests ?? []) } };
};

/** Everybody who is asked is asked to all of a series. */
export function invite(client: Client, one: Placed, guests: readonly string[], optional: boolean): Promise<unknown> {
  const it = client.do('call', { ref: one.calendar.ref, action: 'invite', on: one.seen.id, input: { guests, ...(optional && { optional }) } }, { waits: true, quiet: true });
  return it.done.then(() => say(guests.length === 1 ? 'They are invited' : `${guests.length} people are invited`, it.undo));
}

export function uninvite(client: Client, one: Placed, who: string): void {
  const it = client.do('call', { ref: one.calendar.ref, action: 'uninvite', on: one.seen.id, input: { guests: [who] } }, {
    waits: true, guess: guessOpen(one, (guests) => guests.filter((guest) => (guest.user ?? guest.email ?? guest.name) !== who)),
  });
  say('They are off the list', it.undo);
}

/** Adds an event, which stands in the grid before the server has it. */
export function add(client: Client, ref: string, times: Times, zone: ZoneClock, fields: Record<string, unknown>): Promise<unknown> {
  const id = `coming ${coming.size + 1}`;
  const guess: Seen = { id, title: String(fields.title), ...asSeen(times, zone), busy: true };
  const it = client.do('call', { ref, action: 'add', input: { ...asInput(times, zone), zone: zone.name, ...fields } }, {
    waits: true, quiet: true,
    // In every month that is in sight. Which one it belongs to follows from its
    // time, and the same event twice is drawn once.
    guess: guessLook(ref, (events) => [...events, guess]),
  });
  const real = it.done.then((answer) => String((answer.reply as { id: string }).id));
  coming.set(id, real);
  return real.then(() => say(`${String(fields.title)} is added`, it.undo));
}

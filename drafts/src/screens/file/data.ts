// How each file got the way it is, and what people said about it. Only this
// screen needs it. A file that is not in here has one version and no comments.

import { ACTIVITY } from '../../data/access.ts';
import { clock, day, daysAgo, hoursAgo, minutesAgo, NOW } from '../../data/time.ts';
import type { Item } from '../../data/types.ts';
import { create, edit, get, inside, trash } from '../../shared/store.ts';
import { HANDBOOK } from './handbook.ts';

/** What a picture looked like. The drafts have no photographs, so an earlier
 * version is a drawing with something done to it. */
export interface Look {
  seed: number;
  crooked?: true;
  dull?: true;
  dust?: true;
}

export interface Version {
  by: string;
  at: number;
  /** Follows a name: "Dana replaced the picture". */
  did: string;
  /** How much of the file changed, from 0 to 1. */
  much: number;
  look?: Look;
  text?: () => string;
}

export type Place =
  | { x: number; y: number }
  | {
      quote: string;
      /** The line it was on, for words that appear more than once. */
      line?: string;
    };

export interface Remark {
  who: string;
  at: number;
  text: string;
  /** Written without a connection. */
  waiting?: true;
}

export interface Thread {
  id: string;
  remarks: Remark[];
  place?: Place;
  /** The drawing it points at, which may have been replaced since. */
  seed?: number;
  done?: true;
}

/** Two copies of one file that nobody has chosen between yet. */
export interface Fork {
  mine: Version;
  theirs: Version;
}

const words = (text: string) => () => text;
/** So not everything was saved at the same minute. */
const on = (days: number, minutes: number) => daysAgo(days) + minutes * 60_000;

const BRIEF_NOW = get('brief').body ?? '';
/** The brief, going back: each line takes one change out again. */
const BRIEF: string[] = [BRIEF_NOW];
for (const [now, before] of [
  [/\n## Open questions[\s\S]*$/, ''],
  ['# Launch brief', '# Boathouse booking'],
  [' on 14 January. This page says what has to be true by then and who is looking after it.', ' in January.'],
  [', about 140 of them. They', '. They'],
  ['## What can wait\n\nPayments. Dana still sends the invoices, and that is fine for one season.\n', ''],
  ['- See who has the boat right now\n- Get a message when the weather closes the harbor\n', '- See who has the boat right now\n- Pay by card\n'],
  [/## Who it is for[\s\S]*?(?=## What has)/, ''],
] as const) BRIEF.unshift((BRIEF[0] ?? '').replace(now, before));
const brief = (n: number) => words(BRIEF[n] ?? '');

const BUDGET = get('budget').body ?? '';

const versions = new Map<string, Version[]>([
  ['hero', [
    { by: 'lee', at: on(26, 385), did: 'added it', much: 1, look: { seed: 34, crooked: true, dull: true, dust: true } },
    { by: 'lee', at: on(26, 394), did: 'straightened the horizon', much: 0.35, look: { seed: 34, dull: true, dust: true } },
    { by: 'claude', at: on(21, 40), did: 'took out the dust', much: 0.12, look: { seed: 34, dull: true } },
    { by: 'dana', at: on(12, 368), did: 'made it warmer', much: 0.5, look: { seed: 34 } },
    { by: 'dana', at: hoursAgo(5), did: 'replaced the picture', much: 1, look: { seed: 7 } },
  ]],
  ['brief', [
    { by: 'dana', at: on(22, 95), did: 'wrote the first list', much: 0.5, text: brief(0) },
    { by: 'sam', at: on(17, 312), did: 'added "Who it is for"', much: 0.6, text: brief(1) },
    { by: 'lee', at: on(12, -84), did: 'swapped cards for weather messages', much: 0.2, text: brief(2) },
    { by: 'dana', at: on(9, 221), did: 'added "What can wait"', much: 0.4, text: brief(3) },
    { by: 'claude', at: on(6, 47), did: 'counted the people', much: 0.1, text: brief(4) },
    { by: 'dana', at: on(3, 269), did: 'set the date', much: 0.3, text: brief(5) },
    { by: 'dana', at: hoursAgo(20), did: 'changed the title', much: 0.1, text: brief(6) },
    { by: 'claude', at: minutesAgo(3), did: 'added "Open questions"', much: 0.45, text: brief(7) },
  ]],
  ['handbook', HANDBOOK],
  ['budget', [
    { by: 'dana', at: on(15, 130), did: 'added it', much: 1, text: words(BUDGET) },
    { by: 'dana', at: on(8, 262), did: 'added "This winter"', much: 0.6, text: words(`${BUDGET}\n## This winter\n\n- Roof, 8,400\n- Ropes, 320\n- Life jackets, 610\n`) },
  ]],
  ['lease', [
    { by: 'dana', at: daysAgo(33), did: 'added it', much: 1 },
    { by: 'dana', at: daysAgo(20), did: 'replaced it with the signed copy', much: 0.8 },
  ]],
]);

const forks = new Map<string, Fork>([
  ['budget', {
    mine: { by: 'sam', at: daysAgo(2) - 95 * 60_000, did: 'put in the new roof price', much: 0.3, text: words(`${BUDGET}\n## This winter\n\n- Roof, 9,150 with the gutters\n- Ropes, 320\n- Life jackets, 610\n- Paint, 140\n`) },
    theirs: { by: 'dana', at: daysAgo(2), did: 'planned the spring', much: 0.3, text: words(`${BUDGET}\n## This winter\n\n- Roof, 8,400\n- Ropes, 320\n- Life jackets, 610\n\n## In spring\n\n- A second ladder, 90\n- Paddles, 75\n`) },
  }],
]);

const threads = new Map<string, Thread[]>([
  ['hero', [
    {
      id: 'boats', seed: 7, place: { x: 0.628, y: 0.6 },
      remarks: [
        { who: 'lee', at: hoursAgo(4), text: 'Can we lose these two? They are not our boats.' },
        { who: 'dana', at: hoursAgo(3), text: 'They were there. I would leave them.' },
      ],
    },
    { id: 'sky', seed: 7, place: { x: 0.8, y: 0.2 }, remarks: [{ who: 'sam', at: hoursAgo(2), text: 'The headline goes here, so please keep this corner empty.' }] },
    { id: 'mast', seed: 34, place: { x: 0.358, y: 0.5 }, remarks: [{ who: 'claude', at: on(11, -70), text: 'On a phone the headline runs into this mast.' }] },
  ]],
  ['brief', [
    {
      id: 'count', place: { quote: 'about 140 of them' },
      remarks: [
        { who: 'sam', at: minutesAgo(48), text: 'Is that people or boats? I count 128 people.' },
        { who: 'claude', at: minutesAgo(41), text: 'Boats. 12 people rent two.' },
      ],
    },
    { id: 'phone', place: { quote: 'Do we keep the phone line open on Saturdays?' }, remarks: [{ who: 'dana', at: minutesAgo(2), text: 'Yes, until March.' }] },
  ]],
  ['handbook', [
    {
      id: 'log', place: { quote: 'before leaving, not after' },
      remarks: [
        { who: 'dana', at: on(4, 25), text: 'Three people forgot this week. One of them was me.' },
        { who: 'sam', at: on(4, 100), text: 'There is a pen on a string now.' },
      ],
    },
  ]],
  ['lease', [
    { id: 'signed', remarks: [{ who: 'dana', at: daysAgo(20), text: 'This is the signed one. The draft is one version back.' }] },
  ]],
]);

export function versionsOf(item: Item): Version[] {
  const known = versions.get(item.id);
  if (known) return known;
  const only: Version = { by: item.by, at: item.at, did: 'added it', much: 1 };
  if (item.kind === 'picture') only.look = { seed: item.seed ?? 1 };
  if (item.body !== undefined) only.text = words(item.body);
  return [only];
}

export const threadsOf = (item: Item): Thread[] => threads.get(item.id) ?? [];
export const forkOf = (item: Item): Fork | undefined => forks.get(item.id);

/** Saves threads and draws the screen again. */
function keep(item: Item, next: Thread[]) {
  threads.set(item.id, next);
  edit(item.id, {});
}

/** Each of these returns what undoes it. */
export function comment(item: Item, remark: Remark, to: Pick<Thread, 'place' | 'seed'>): { id: string; undo: () => void } {
  const id = `own-${threadsOf(item).length}-${remark.text.length}`;
  keep(item, [...threadsOf(item), { id, remarks: [remark], ...to }]);
  return { id, undo: () => keep(item, threadsOf(item).filter((one) => one.id !== id)) };
}

export function reply(item: Item, id: string, remark: Remark) {
  keep(item, threadsOf(item).map((one) => (one.id === id ? { ...one, remarks: [...one.remarks, remark] } : one)));
}

export function finish(item: Item, id: string): () => void {
  const before = threadsOf(item);
  keep(item, before.map((one) => (one.id === id ? { ...one, done: true } : one)));
  return () => keep(item, before);
}

/** What the rest of the app knows about a file, after it became this version. */
function become(item: Item, version: Version) {
  edit(item.id, {
    by: version.by,
    at: version.at,
    ...(version.look && { seed: version.look.seed }),
    ...(version.text && { body: version.text() }),
  });
}

/** Makes an old version the newest one. Nothing in between is lost. */
export function bringBack(item: Item, old: Version, by: string): () => void {
  const before = versionsOf(item);
  const fresh: Version = { ...old, by, at: NOW, did: `brought back ${day(old.at)}, ${clock(old.at)}`, much: 0.8 };
  versions.set(item.id, [...before, fresh]);
  become(item, fresh);
  return () => {
    versions.set(item.id, before);
    edit(item.id, item);
  };
}

/** Ends a fork. The other copy stays in the history, just before this one. */
export function pick(item: Item, which: 'mine' | 'theirs'): () => void {
  const fork = forkOf(item);
  if (!fork) return () => {};
  const before = versionsOf(item);
  const kept = fork[which];
  versions.set(item.id, [...before, which === 'mine' ? fork.theirs : fork.mine, kept]);
  forks.delete(item.id);
  become(item, kept);
  edit(item.id, { live: undefined });
  return () => {
    versions.set(item.id, before);
    forks.set(item.id, fork);
    edit(item.id, item);
  };
}

/** Ends a fork by making a second file of this person's copy. */
export function split(item: Item, name: string): () => void {
  const fork = forkOf(item);
  if (!fork) return () => {};
  const undo = pick(item, 'theirs');
  const id = `${item.id}-mine`;
  const { live: _, ...rest } = item;
  create({ ...rest, id, name, by: fork.mine.by, at: fork.mine.at, body: fork.mine.text?.() ?? '' });
  return () => {
    undo();
    trash(id);
  };
}

export interface Line {
  who: string;
  did: string;
  at: number;
  /** The version it made. */
  version?: number;
  /** It is still going on. */
  now?: true;
}

/** Everything that happened to a file, newest first. Comments are left out,
 * since they are right above. Only an Admin sees who else opened it. */
export function activityOf(item: Item, me: string, admin: boolean, offline: boolean): Line[] {
  const made: Line[] = versionsOf(item).map(({ by, did, at }, version) => ({ who: by, did, at, version }));
  const other = ACTIVITY.filter((one) => one.on === item.id && !made.some((line) => line.who === one.who && line.at === one.at))
    .map(({ who, did, at }): Line => (did.includes('now') ? { who, did, at, now: true } : { who, did, at }))
    .filter((one) => !one.did.startsWith('commented') && !(offline && one.now) && (admin || one.who === me || !one.did.startsWith('opened')));
  return [...made, ...other].sort((a, b) => b.at - a.at);
}

const order = new Intl.Collator('en', { numeric: true });
const sorted = new Map<string, string[]>();

/** The pictures in the same folder, in the order the tree shows them. */
export function picturesBeside(item: Item): string[] {
  const folder = item.parent ?? 'root';
  const all = inside(folder).filter((one) => one.kind === 'picture');
  const had = sorted.get(folder);
  // Sorting 50,000 names for every step would be felt, so the last answer is
  // kept while it still fits.
  if (had?.length === all.length) {
    const at = had.indexOf(item.id);
    const name = (i: number) => get(had[i] ?? item.id).name;
    if (at >= 0 && order.compare(name(at - 1), item.name) <= 0 && order.compare(item.name, name(at + 1)) <= 0) return had;
  }
  const ids = all.sort((a, b) => order.compare(a.name, b.name)).map((one) => one.id);
  sorted.set(folder, ids);
  return ids;
}

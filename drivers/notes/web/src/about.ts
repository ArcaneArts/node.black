// What is known about a note from its name, its folder and how it begins. No
// screen and no server, so that all of it can be tested by itself.

import { nameFor, titleOf } from '@node-black/app/names';
import type { Entry } from '@node-black/client';
import type { Words } from '@node-black/ui';

export interface Note {
  id: string;
  entry: Entry;
  title: string;
  /** How it begins, after the title. */
  start: string;
  at: number;
  /** The folder it is in. */
  folder: { ref: string; name: string } | undefined;
}

/** Names of folders with a meaning here. */
export const JOURNAL = 'journal';
export const TEMPLATES = 'templates';
export const isTemplate = (one: Note): boolean => one.folder?.name.toLowerCase() === TEMPLATES;
/** The day of a page in a journal, which is its name. Minutes of a meeting can
 * be called after a day too, and are notes like any other. */
export const dayOfNote = (one: Pick<Note, 'title' | 'folder'>): string | null => (one.folder?.name.toLowerCase() === JOURNAL ? (/^\d{4}-\d{2}-\d{2}(?=$|\D)/.exec(one.title)?.[0] ?? null) : null);

/** A text without its title in front of it. A file that somebody called `varnish` is
 * not the title of `Varnish test`, so big and small letters count. */
export function startOf(text: string, title: string): string {
  const plain = text.replace(/\s+/g, ' ').trim();
  return (plain.startsWith(title) && /^(\s|$)/.test(plain.slice(title.length)) ? plain.slice(title.length) : plain).trim();
}

export function noteOf(entry: Entry, text = ''): Note {
  const title = titleOf(entry.name);
  const folder = entry.above.at(-1);
  return { id: entry.ref, entry, title, start: startOf(text, title), at: entry.changed ?? entry.made ?? 0, folder: folder && { ref: folder.ref, name: folder.name } };
}

export const latestFirst = (a: Note, b: Note): number => b.at - a.at || a.title.localeCompare(b.title);

/** Which of these have what somebody typed, for when the server cannot say. */
export function among(notes: readonly Note[], text: string): Note[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  return notes.filter(({ title, start }) => words.every((word) => title.toLowerCase().includes(word) || start.toLowerCase().includes(word)));
}

const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
/** `December`, with the year if it is not this one. */
export function monthOf(day: string, today: string): string {
  const [year = '', month = '1'] = day.split('-');
  return `${MONTHS[Number(month) - 1] ?? ''}${today.startsWith(year) ? '' : ` ${year}`}`;
}
/** The heading a note stands under. `day` and `today` are such as `2026-12-24`. */
export function groupOf(day: string, today: string): string {
  const apart = Math.round((Date.parse(today) - Date.parse(day)) / 86_400_000);
  if (apart <= 0) return 'Today';
  if (apart === 1) return 'Yesterday';
  if (apart < 7) return 'Last seven days';
  return monthOf(day, today);
}

/** Whether a name goes with a title: `Boats.md` and `Boats 2.md` with "Boats". */
export function follows(name: string, title: string): boolean {
  const stem = titleOf(name).toLowerCase();
  if (/^new note(?: \d+)?$/.test(stem)) return true;
  const own = titleOf(nameFor(title)).toLowerCase();
  return stem === own || (stem.startsWith(`${own} `) && /^\d+$/.test(stem.slice(own.length + 1)));
}

/** `Thursday 24 December`, for `2026-12-24`. */
export function dayTitle(date: string): string {
  const day = new Date(`${date}T12:00:00Z`);
  return day.toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'UTC' }).replace(',', '');
}

/** Puts in what a template leaves open. */
export function fill(template: string, { words, at, title }: { words: Words; at: number; title: string }): string {
  const known: Record<string, string> = { date: words.date(at), day: dayTitle(words.date(at)), time: words.clock(at), title };
  return template.replace(/\{\{\s*(\w+)\s*\}\}/g, (all, name: string) => known[name.toLowerCase()] ?? all);
}

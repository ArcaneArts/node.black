// Every note somebody can open, the latest first, each with how it begins.

import { titleOf } from '@node-black/app';
import { type Entry, useList } from '@node-black/client';
import { useEffect, useMemo, useState } from 'react';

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
/** The day of a page in a journal, which is its name. */
export const dayOfNote = (one: Pick<Note, 'title'>): string | null => /^\d{4}-\d{2}-\d{2}(?=$|\D)/.exec(one.title)?.[0] ?? null;

/** How notes begin, kept on this device so that the list is whole without a
 * connection. */
const KEPT = 'notes.starts';
type Starts = Record<string, string>;
function read(): Starts {
  try {
    return JSON.parse(localStorage.getItem(KEPT) ?? '{}') as Starts;
  } catch {
    return {};
  }
}

/** A text without its title in front of it. */
export function startOf(text: string, title: string): string {
  const plain = text.replace(/\s+/g, ' ').trim();
  return (plain.toLowerCase().startsWith(title.toLowerCase()) ? plain.slice(title.length) : plain).trim();
}

export function noteOf(entry: Entry, text = ''): Note {
  const title = titleOf(entry.name);
  const folder = entry.above.at(-1);
  return { id: entry.ref, entry, title, start: startOf(text, title), at: entry.changed ?? entry.made ?? 0, folder: folder && { ref: folder.ref, name: folder.name } };
}

export const latestFirst = (a: Note, b: Note): number => b.at - a.at || a.title.localeCompare(b.title);

export function useNotes(): { notes: readonly Note[]; loading: boolean; error: Error | undefined } {
  const { items, more, bringMore, loading, error } = useList('find', { kind: 'note', limit: 1000 });
  useEffect(() => { if (more) bringMore(); }, [more, items.length, bringMore]);
  // The search has the beginning of each text, so nothing has to be opened.
  const { items: found } = useList('search', { text: '', kind: 'note', limit: 200 });
  const [starts, setStarts] = useState(read);
  useEffect(() => {
    if (found.length === 0) return;
    setStarts((old) => {
      const next = { ...old };
      for (const one of found) next[one.ref] = one.text;
      try {
        // The latest ones, which come first.
        const few = Object.fromEntries(found.map((one) => [one.ref, one.text.slice(0, 160)]));
        localStorage.setItem(KEPT, JSON.stringify(few));
      } catch { /* No room, or a private window. */ }
      return next;
    });
  }, [found]);
  const notes = useMemo(() => items.filter((one) => one.level !== null && !one.trashed).map((one) => noteOf(one, starts[one.ref])).sort(latestFirst), [items, starts]);
  return { notes, loading, error };
}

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

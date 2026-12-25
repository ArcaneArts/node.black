// Making notes: a new one, today's page, one from a template, and a thought
// written down in passing.

import { go, nameFor, toApp } from '@node-black/app';
import { type Client, type Entry, newId, nodeOf } from '@node-black/client';
import { say, type Words } from '@node-black/ui';
import { dayOfNote, JOURNAL, type Note, noteOf } from './notes.ts';

export interface Making {
  client: Client;
  words: Words;
  notes: readonly Note[];
}

/** One of somebody's own folders, by name. It is made the first time. Without a
 * connection it may be there and not be known here, so a name that is taken is
 * no reason to refuse it. */
export async function own(client: Client, ...names: string[]): Promise<string> {
  let ref = `node:${client.me}`;
  for (const name of names) {
    const { items } = await client.ask('list', { ref }).catch(() => ({ items: [] as Entry[] }));
    const found = items.find((one) => one.holds_nodes && one.name.toLowerCase() === name);
    if (found) { ref = found.ref; continue; }
    const id = newId();
    client.do('create', { in: ref, id, name, kind: 'folder', rename: true });
    ref = `node:${id}`;
  }
  return ref;
}

/** Makes a note and opens it. */
export function make({ client }: Making, folder: string, name: string, text: string): string {
  const id = newId();
  client.do('create', { in: folder, id, name, kind: 'note', text, rename: true });
  return `node:${id}`;
}
export const show = (ref: string, fresh = false): void => go(`${toApp('notes', nodeOf(ref))}${fresh ? '?new' : ''}`);

export async function newNote(it: Making, folder?: string): Promise<void> {
  show(make(it, folder ?? (await own(it.client, 'notes')), 'new note.md', '# '), true);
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

/** Today's page, and whether it was just made. */
async function todays(it: Making): Promise<{ ref: string; made: boolean }> {
  const { client, words, notes } = it;
  const at = client.now();
  const day = words.date(at);
  const mine = (one: Note) => dayOfNote(one) === day && one.entry.above.some((each) => each.ref === `node:${client.me}`);
  const found = notes.find(mine);
  if (found) return { ref: found.id, made: false };
  const folder = await own(client, JOURNAL);
  // It may be there already, and not in the list yet.
  const there = (await client.ask('list', { ref: folder }).catch(() => ({ items: [] as Entry[] }))).items.find((one) => dayOfNote(noteOf(one)) === day);
  if (there) return { ref: there.ref, made: false };
  const template = notes.find((one) => one.folder?.name.toLowerCase() === 'templates' && ['day', 'journal', 'today'].includes(one.title.toLowerCase()));
  const title = dayTitle(day);
  const text = template && (await client.ask('read', { ref: template.id }).catch(() => null))?.text;
  return { ref: make(it, folder, `${day}.md`, text ? fill(text, { words, at, title }) : `# ${title}\n\n`), made: true };
}

export async function today(it: Making): Promise<void> {
  const { ref, made } = await todays(it);
  show(ref, made);
}

/** Adds a line to today's page, without going there. */
export async function writeDown(it: Making, text: string): Promise<void> {
  const { client, words } = it;
  const { ref } = await todays(it);
  const line = `- ${words.clock(client.now())} ${text.trim().replace(/\n/g, '\n  ')}`;
  const sent = client.do('call', { ref, action: 'add', input: { text: line } }, { waits: true });
  say('Written down on today\'s page', sent.undo);
}

export async function fromTemplate(it: Making, template: Note, folder?: string): Promise<void> {
  const { client, words } = it;
  const text = (await client.ask('read', { ref: template.id })).text ?? '';
  const filled = fill(text, { words, at: client.now(), title: template.title });
  show(make(it, folder ?? (await own(client, 'notes')), nameFor(template.title), filled), true);
}

export async function asTemplate(it: Making, note: Entry, title: string): Promise<void> {
  const { client } = it;
  const text = (await client.ask('read', { ref: note.ref })).text ?? '';
  const ref = make(it, await own(client, 'notes', 'templates'), nameFor(title), text);
  say(`${title} is a template now`, () => client.do('trash', { ref }));
}

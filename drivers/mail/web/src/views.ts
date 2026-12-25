// The parts of a mailbox: what each shows, and in what order.

import type { Only, Test } from '@node-black/client';
import type { Icon } from '@node-black/ui';
import { Archive, Clock, Folder as FolderIcon, Hourglass, Inbox, Layers, Send, ShieldAlert, Star, Tag, Trash2 } from 'lucide-react';
import type { Folder } from './model.ts';

export interface View {
  /** Also its place in the address. */
  id: string;
  name: string;
  icon: Icon;
  /** The field that says when, which it is sorted by. */
  by: string;
  /** What comes back first stands first. Everywhere else the newest does. */
  up?: true;
  only: readonly Only[];
  /** What it says when there is nothing in it. */
  empty: { title: string; text?: string };
}

const there = (field: string): Only => ({ field, is: 'there', value: null });
const missing = (field: string): Only => ({ field, is: 'missing', value: null });
const inside = (folder: string): Only => ({ field: 'folders', is: 'has', value: folder });

const all: View[] = [
  { id: 'inbox', name: 'Inbox', icon: Inbox, by: 'inbox', only: [there('inbox')], empty: { title: 'Nothing left to do', text: 'New mail shows up here.' } },
  { id: 'waiting', name: 'Waiting', icon: Hourglass, by: 'inbox', only: [there('inbox'), there('waiting')], empty: { title: 'Nobody is waiting for you' } },
  { id: 'later', name: 'Later', icon: Clock, by: 'snoozed', up: true, only: [there('snoozed')], empty: { title: 'Nothing is put off', text: 'Snooze a conversation, and it comes back when you say.' } },
  { id: 'starred', name: 'Starred', icon: Star, by: 'starred', only: [there('starred')], empty: { title: 'No stars yet' } },
  { id: 'sent', name: 'Sent', icon: Send, by: 'at', only: [inside('sent')], empty: { title: 'Nothing sent yet' } },
  { id: 'archive', name: 'Archive', icon: Archive, by: 'at', only: [inside('archive')], empty: { title: 'Nothing in the archive yet' } },
  { id: 'all', name: 'Everything', icon: Layers, by: 'at', only: [], empty: { title: 'No mail yet' } },
  { id: 'spam', name: 'Spam', icon: ShieldAlert, by: 'at', only: [inside('spam')], empty: { title: 'No spam' } },
  { id: 'trash', name: 'Trash', icon: Trash2, by: 'at', only: [inside('trash')], empty: { title: 'The trash is empty' } },
];
const first = all[0] as View;

/** The ones in the line above the list. The rest are behind "More". */
export const TABS: readonly View[] = all.slice(0, 3);
export const MORE: readonly View[] = all.slice(3);

/** A folder or a label somebody made. */
export const viewOf = (folder: Folder): View => ({
  id: `in:${folder.id}`,
  name: folder.name,
  icon: folder.label ? Tag : FolderIcon,
  by: 'at',
  only: [folder.label ? { field: 'labels', is: 'has', value: folder.id } : inside(folder.id)],
  empty: { title: folder.label ? 'Nothing has this label' : 'Nothing in this folder' },
});

export function viewAt(id: string, folders: readonly Folder[]): View {
  const known = all.find((one) => one.id === id);
  if (known) return known;
  const folder = folders.find((one) => `in:${one.id}` === id);
  return folder ? viewOf(folder) : first;
}

export const UNREAD: Only = there('unread');
export const NOT_READ_LATER: Only = missing('snoozed');

/** Whether a record passes these tests. The same rules as on the server, for
 * showing a change before the server has answered. */
export function passes(tests: readonly Test[], fields: Readonly<Record<string, unknown>>): boolean {
  return tests.every((test) => {
    if ('all' in test) return passes(test.all, fields);
    if ('any' in test) return test.any.some((one) => passes([one], fields));
    if ('none' in test) return !test.none.some((one) => passes([one], fields));
    const { field, is, value } = test;
    const found = fields[field] ?? null;
    switch (is) {
      case 'there': return found !== null;
      case 'missing': return found === null;
      case 'equal': return found === value;
      case 'not': return found !== value;
      case 'has': return Array.isArray(found) ? found.includes(value) : typeof found === 'string' && typeof value === 'string' && found.toLowerCase().includes(value.toLowerCase());
      case 'below': return typeof found === 'number' && typeof value === 'number' && found < value;
      case 'at_least': return typeof found === 'number' && typeof value === 'number' && found >= value;
      case 'one_of': return Array.isArray(value) && value.includes(found);
      default: {
        const never: never = is;
        return never;
      }
    }
  });
}

// Everything that can be done to a conversation, for the menu, the keys, the
// swipes and the command bar.

import type { Client } from '@node-black/client';
import { type Acts, acts, type Action, quoted, say } from '@node-black/ui';
import { Archive, BellOff, CalendarPlus, Clock, FolderInput, FolderSearch, Inbox, Link, ListPlus, Mail, MailOpen, Reply, ShieldAlert, Star, Tag, Trash2, UserPlus } from 'lucide-react';
import { go, type Links, toRef } from '@node-black/app';
import { type Sorting, sort } from './do.ts';
import type { Talk } from './model.ts';

/** Why nothing can be sent from an inbox that only keeps what was brought in. */
export const NO_ADDRESS = 'This inbox has no address to send from';

export interface Asks {
  client: Client;
  /** The inboxes without an address, by their refs. */
  mute: ReadonlySet<string>;
  answer: (talk: Talk) => void;
  snooze: (talks: readonly Talk[]) => void;
  move: (talks: readonly Talk[]) => void;
  label: (talks: readonly Talk[]) => void;
  assign: (talks: readonly Talk[]) => void;
  links: Links;
  /** Turns it into something else, with a link back. */
  turn: (talk: Talk, into: 'tasks' | 'events') => void;
}

const inside = (talk: Talk, folder: string): boolean => talk.folders.includes(folder);
const needsWrite = (talk: Talk): string | undefined => (talk.inbox.level === 'read' ? 'Needs Write' : undefined);
const command = (what: string, more = '') => (talk: Talk) => `nbk do ${quoted(talk.inbox.name)} ${what} --on ${talk.id}${more}`;

/** The same for one and for many. */
export function talkActs(asks: Asks): { one: Acts<Talk>; many: Acts<readonly Talk[]> } {
  const { client } = asks;
  const does = (sorting: Sorting) => (talk: Talk) => sort(client, [talk], sorting);
  const a = acts<Talk>()('mail', {
    answer: { label: 'Reply', icon: Reply, keys: 'R', not: (talk) => (asks.mute.has(talk.inbox.ref) ? NO_ADDRESS : needsWrite(talk)), does: (talk) => asks.answer(talk) },
    archive: { label: 'Archive', icon: Archive, keys: 'E', fits: (talk) => inside(talk, 'inbox'), not: needsWrite, command: command('archive'), does: does({ action: 'archive', says: 'Archived' }) },
    inbox: { label: 'Move to inbox', icon: Inbox, keys: 'E', fits: (talk) => !inside(talk, 'inbox'), not: needsWrite, command: command('to_inbox'), does: does({ action: 'to_inbox', says: 'In the inbox' }) },
    snooze: { label: 'Snooze', icon: Clock, keys: 'H', fits: (talk) => talk.snoozed === undefined, not: needsWrite, does: (talk) => asks.snooze([talk]) },
    back: { label: 'Bring back now', icon: Clock, keys: 'H', fits: (talk) => talk.snoozed !== undefined, not: needsWrite, does: does({ action: 'bring_back', says: 'Back in the inbox' }) },
    star: { label: 'Star', icon: Star, keys: 'S', on: (talk) => talk.starred, not: needsWrite, does: (talk) => sort(client, [talk], talk.starred ? { action: 'unstar', says: 'Star removed' } : { action: 'star', says: 'Starred' }) },
    read: { label: 'Mark as read', icon: MailOpen, keys: 'U', fits: (talk) => talk.unread > 0, not: needsWrite, does: does({ action: 'read', says: 'Marked as read' }) },
    unread: { label: 'Mark as unread', icon: Mail, keys: 'U', fits: (talk) => talk.unread === 0, not: needsWrite, does: does({ action: 'unread', says: 'Marked as unread' }) },
    assign: { label: 'Assign', icon: UserPlus, keys: 'A', not: needsWrite, does: (talk) => asks.assign([talk]) },
    move: { label: 'Move', icon: FolderInput, keys: 'V', not: needsWrite, does: (talk) => asks.move([talk]) },
    label: { label: 'Label', icon: Tag, keys: 'L', not: needsWrite, does: (talk) => asks.label([talk]) },
    mute: { label: 'Mute', icon: BellOff, keys: 'M', on: (talk) => talk.muted, not: needsWrite, does: (talk) => sort(client, [talk], talk.muted ? { action: 'unmute', says: 'Not muted any more' } : { action: 'mute', says: 'Muted' }) },
    task: { label: 'Make a task', icon: ListPlus, keys: 'T', does: (talk) => asks.turn(talk, 'tasks') },
    event: { label: 'Make an event', icon: CalendarPlus, does: (talk) => asks.turn(talk, 'events') },
    copy: { label: 'Copy link', icon: Link, does: (talk) => asks.links.copy(toRef(talk.key)) },
    show: { label: 'Show in tree', icon: FolderSearch, does: (talk) => go(`${toRef(talk.inbox.ref)}?files`) },
    spam: { label: 'This is spam', icon: ShieldAlert, fits: (talk) => !inside(talk, 'spam'), not: needsWrite, does: does({ action: 'spam', says: 'Moved to spam' }) },
    trash: { label: 'Move to trash', icon: Trash2, keys: 'Backspace', fits: (talk) => !inside(talk, 'trash'), not: needsWrite, command: command('trash'), does: does({ action: 'trash', says: 'In the trash' }) },
    remove: { label: 'Delete for good', icon: Trash2, fits: (talk) => inside(talk, 'trash') || inside(talk, 'spam'), not: needsWrite, does: (talk) => { client.do('call', { ref: talk.inbox.ref, action: 'delete', on: talk.id, input: {} }); say(`Deleted for good: ${talk.subject}`); } },
  });
  const all = (id: string, one: Action<Talk>, how: (talks: readonly Talk[]) => void): Action<readonly Talk[]> => ({
    id: `mail.${id}`, label: typeof one.label === 'string' ? one.label : id, icon: one.icon, keys: one.keys,
    not: (talks) => talks.map(needsWrite).find((why) => why !== undefined), does: how,
  });
  const together = (sorting: Sorting) => (talks: readonly Talk[]) => sort(client, talks, sorting);
  return {
    one: [a.answer, a.archive, a.inbox, a.snooze, a.back, a.star, a.read, a.unread, '-', a.assign, a.move, a.label, a.mute, '-', a.task, a.event, a.copy, a.show, '-', a.spam, a.trash, a.remove],
    many: [
      all('archive', a.archive, together({ action: 'archive', says: 'Archived' })), all('snooze', a.snooze, asks.snooze),
      all('read', a.read, together({ action: 'read', says: 'Marked as read' })), all('unread', a.unread, together({ action: 'unread', says: 'Marked as unread' })), all('star', a.star, together({ action: 'star', says: 'Starred' })), '-',
      all('assign', a.assign, asks.assign), all('move', a.move, asks.move), all('label', a.label, asks.label), '-',
      all('spam', a.spam, together({ action: 'spam', says: 'Moved to spam' })), all('trash', a.trash, together({ action: 'trash', says: 'In the trash' })),
    ],
  };
}

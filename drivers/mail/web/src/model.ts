// Mail as screens use it, read from the records of an inbox.

import type { Entry, NodeRecord } from '@node-black/client';

const text = (record: NodeRecord, field: string): string => (typeof record.fields[field] === 'string' ? record.fields[field] : '');
const number = (record: NodeRecord, field: string): number | undefined => (typeof record.fields[field] === 'number' ? record.fields[field] : undefined);
const yes = (record: NodeRecord, field: string): boolean => record.fields[field] === true;
const texts = (record: NodeRecord, field: string): string[] => {
  const all = record.fields[field];
  return Array.isArray(all) ? all.filter((one): one is string => typeof one === 'string') : [];
};

/** A conversation, as a list shows it. */
export interface Talk {
  /** Unique over all inboxes. */
  key: string;
  id: string;
  inbox: Entry;
  subject: string;
  /** Names, the first writer first. `me` is this inbox. */
  who: readonly string[];
  at: number;
  start: string;
  count: number;
  unread: number;
  starred: boolean;
  files: number;
  folders: readonly string[];
  labels: readonly string[];
  /** Who looks after it. */
  assigned: string | undefined;
  snoozed: number | undefined;
  waiting: number | undefined;
  muted: boolean;
  record: NodeRecord;
}

export const NO_SUBJECT = 'No subject';

export const talkOf = (inbox: Entry, record: NodeRecord): Talk => ({
  key: `${inbox.ref}#${record.id}`,
  id: record.id,
  inbox,
  subject: text(record, 'subject') || NO_SUBJECT,
  who: texts(record, 'who'),
  at: number(record, 'at') ?? 0,
  start: text(record, 'start'),
  count: number(record, 'count') ?? 1,
  unread: number(record, 'unread') ?? 0,
  starred: number(record, 'starred') !== undefined,
  files: number(record, 'files') ?? 0,
  folders: texts(record, 'folders'),
  labels: texts(record, 'labels'),
  assigned: text(record, 'assigned') || undefined,
  snoozed: number(record, 'snoozed'),
  waiting: number(record, 'waiting'),
  muted: yes(record, 'muted'),
  record,
});

export interface FileIn {
  index: number;
  name: string;
  media: string;
  bytes: number;
}

/** One message. */
export interface Letter {
  id: string;
  /** A ref that survives whatever happens to it. */
  ref: string;
  thread: string;
  at: number;
  from: string;
  name: string;
  to: readonly string[];
  cc: readonly string[];
  /** Where answers should go, if not to who wrote it. */
  replyTo: readonly string[];
  subject: string;
  start: string;
  folders: readonly string[];
  labels: readonly string[];
  unread: boolean;
  starred: boolean;
  /** Sent from this inbox. */
  mine: boolean;
  files: readonly FileIn[];
  invites: boolean;
  bulk: boolean;
  tooBig: boolean;
  /** Taken from a file: which record says by whom, and from where. */
  brought: string | undefined;
  /** Why it is among the spam, if our own server put it there. */
  doubt: string | undefined;
}

export const letterOf = (inbox: Entry, record: NodeRecord): Letter => ({
  id: record.id,
  ref: `${inbox.ref}#message/${record.id}`,
  thread: text(record, 'thread'),
  at: number(record, 'at') ?? 0,
  from: text(record, 'from'),
  name: text(record, 'name') || text(record, 'from') || 'Somebody',
  to: texts(record, 'to'),
  cc: texts(record, 'cc'),
  replyTo: texts(record, 'reply_to'),
  subject: text(record, 'subject') || NO_SUBJECT,
  start: text(record, 'start'),
  folders: texts(record, 'folders'),
  labels: texts(record, 'labels'),
  unread: yes(record, 'unread'),
  starred: yes(record, 'starred'),
  mine: yes(record, 'mine'),
  files: Array.isArray(record.fields.files) ? (record.fields.files as FileIn[]) : [],
  invites: yes(record, 'invites'),
  bulk: yes(record, 'bulk'),
  tooBig: yes(record, 'too_big'),
  brought: text(record, 'brought') || undefined,
  doubt: text(record, 'doubt') || undefined,
});

/** Something in the outbox. */
export interface Out {
  id: string;
  state: 'waiting' | 'sending' | 'sent' | 'unknown' | 'failed' | 'stopped';
  at: number;
  to: readonly string[];
  subject: string;
  text: string;
  who: string | undefined;
  through: string | undefined;
  ai: boolean;
  rule: string | undefined;
  problem: string | undefined;
  thread: string | undefined;
  /** Some of them have it already, and these do not yet. */
  left: readonly string[] | undefined;
}

export const outOf = (record: NodeRecord): Out => ({
  id: record.id,
  state: (text(record, 'state') || 'waiting') as Out['state'],
  at: number(record, 'at') ?? 0,
  to: [...texts(record, 'to'), ...texts(record, 'cc'), ...texts(record, 'bcc')],
  subject: text(record, 'subject') || NO_SUBJECT,
  text: text(record, 'text'),
  who: text(record, 'who') || undefined,
  through: text(record, 'through') || undefined,
  ai: yes(record, 'ai'),
  rule: text(record, 'rule') || undefined,
  problem: text(record, 'problem') || undefined,
  thread: text(record, 'thread') || undefined,
  left: yes(record, 'some') ? texts(record, 'left') : undefined,
});

export interface Folder {
  id: string;
  name: string;
  role: string;
  label: boolean;
}

export const folderOf = (record: NodeRecord): Folder => ({ id: record.id, name: text(record, 'name') || record.id, role: text(record, 'role') || 'other', label: yes(record, 'label') });

/** `Dana <dana@x.org>` taken apart. The name is the address if there is none. */
export function personOf(written: string): { name: string; address: string } {
  const inside = /^(.*)<([^<>]*)>$/.exec(written.trim());
  if (!inside) return { name: written.trim(), address: written.trim() };
  const address = (inside[2] ?? '').trim();
  return { name: (inside[1] ?? '').trim().replace(/^"(.*)"$/, '$1') || address, address };
}

/** The people of a conversation in a few words: `Dana, me, Lee`. */
export const namesOf = (talk: Talk): string => (talk.who.length === 0 ? 'Nobody' : talk.who.map((one) => (one === 'me' && talk.who.length === 1 ? 'You' : one)).join(', '));

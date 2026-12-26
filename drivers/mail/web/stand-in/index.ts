// The mail of the made-up organization, for trying the screens without a
// server. The driver itself is played by a few lines, as far as screens need.

import type { Change, Manifest, NodeRecord } from '@node-black/client';
import type { Acting, PlayedDriver, Seed, World } from '@node-black/client/stand-in';
import manifest from './manifest.json' with { type: 'json' };
import type { Page } from '../src/page.ts';

const [MINUTE, HOUR, DAY] = [60_000, 3_600_000, 86_400_000];
type Fields = Record<string, unknown>;

interface Written {
  id: string;
  thread: string;
  /** How long ago, in minutes. */
  ago: number;
  from: [name: string, address: string];
  to?: string[];
  cc?: string[];
  subject: string;
  text: string;
  folders?: string[];
  labels?: string[];
  unread?: true;
  starred?: true;
  mine?: true;
  bulk?: true;
  files?: { index: number; name: string; media: string; bytes: number }[];
  page?: Partial<Page>;
  invites?: true;
}

const LONG = `Fwd: ${'About the thing we talked about on the phone, the other thing, and one more thing that came up since then, '.repeat(2)}and nothing else`.slice(0, 200);

const SUPPORT: Written[] = [
  { id: 'm1', thread: 't1', ago: 5 * 60, from: ['Noor Aziz', 'noor@aziz.example'], subject: 'Is the harbor closed on Friday?', unread: true, text: 'Hello,\n\nwe wanted to come by on Friday, but somebody told us that the harbor is closed. Is that true? We would be six people, two of them quite small.\n\nThank you,\nNoor' },
  { id: 'm2', thread: 't1', ago: 4 * 60, from: ['Lee', 'support@tidewater.example'], to: ['Noor Aziz <noor@aziz.example>'], mine: true, folders: ['sent'], subject: 'Re: Is the harbor closed on Friday?', text: 'Hello Noor,\n\nonly from noon. The crane is working then, and nobody should be on the jetty. Before that you are welcome, and there is coffee.\n\nLee\n\nNoor Aziz wrote:\n> we wanted to come by on Friday, but somebody told us\n> that the harbor is closed. Is that true?' },
  { id: 'm3', thread: 't1', ago: 185, from: ['Noor Aziz', 'noor@aziz.example'], subject: 'Re: Is the harbor closed on Friday?', unread: true, text: 'Then we come at ten. Can the small ones go on the boat, or is that only for grown-ups?\n\nMore about the boats is at https://tidewater.example/boats, but it does not say.\n\nNoor\n\nOn Thu, 24 Dec 2026 Lee wrote:\n> Hello Noor,\n>\n> only from noon. The crane is working then, and nobody\n> should be on the jetty.' },
  { id: 'm4', thread: 't2', ago: 5 * 60 + 20, from: ['Mika Holm', 'mika@holm.example'], subject: 'Two bookings, one boat', unread: true, text: 'Hi,\n\nsomething went wrong with the second booking. I have two mails that say 14:00, for the same boat. I only need one.\n\nMika', files: [{ index: 2, name: 'booking 1.pdf', media: 'application/pdf', bytes: 84_000 }, { index: 3, name: 'booking 2.pdf', media: 'application/pdf', bytes: 84_200 }] },
  { id: 'm5', thread: 't3', ago: 27 * 60, from: ['Harbor office', 'office@harbor.example'], subject: 'Crane on Friday', text: 'The crane is yours until noon. After that it goes to the fishing boats.', starred: true, page: {
    html: '<div>The crane is yours until noon. After that it goes to the fishing boats.</div><div><br></div><div>On Thu, 24 Dec 2026 at 09:12, Dana wrote:</div><blockquote>Can we have the crane on Friday?</blockquote>',
  } },
  { id: 'm6', thread: 't4', ago: 30 * 60, from: ['Milo Brandt', 'milo@brandt.example'], subject: 'Cannot sign in', text: 'It says that my key is not known. I got a new phone last week, maybe that is why.', labels: ['l-urgent'] },
  { id: 'm7', thread: 't5', ago: 2 * 24 * 60, from: ['Rope & Sail', 'news@ropesail.example'], subject: 'Everything for the winter', bulk: true, text: 'Covers, ropes and lamps, a third off until Sunday.', page: {
    html: '<table width="100%" style="font-family:Georgia,serif"><tr><td align="center"><h1 style="color:#234">Everything for the winter</h1><p>Covers, ropes and lamps, a third off until Sunday.</p><p><img data-outside="outside-700/0.png" width="420" height="180" alt="Ropes"></p><p><a href="https://ropesail.example/winter" style="background:#234;color:#fff;padding:12px 20px;border-radius:6px;text-decoration:none">Have a look</a></p></td></tr></table>',
    outside: 1, unsubscribe: { how: 'here' },
  } },
  { id: 'm8', thread: 't6', ago: 50, from: ['Dana', 'dana@tidewater.example'], subject: 'Launch call', unread: true, invites: true, text: 'Fifteen minutes, to go through the list once more.', page: {
    invite: { method: 'REQUEST', title: 'Launch call', place: 'The boathouse', text: null, start: { at: 0 }, end: { at: 0 }, repeats: null, from: { address: 'dana@tidewater.example', name: 'Dana' }, who: [{ address: 'support@tidewater.example', name: 'Tidewater', says: 'NEEDS-ACTION' }, { address: 'lee@tidewater.example', name: 'Lee', says: 'ACCEPTED' }] },
  } },
  { id: 'm9', thread: 't7', ago: 9 * 60, from: ['service@harbor-bank.example', 'win@prizes.invalid'], subject: 'Your account was closed', unread: true, folders: ['spam'], text: 'Sign in within 24 hours to keep it.', page: {
    html: '<p>Sign in within 24 hours to keep it.</p><p><a href="https://prizes.invalid/x">https://harbor-bank.example</a></p>',
    warnings: [{ what: 'other_name', claims: 'service@harbor-bank.example', is: 'win@prizes.invalid' }, { what: 'link', says: 'harbor-bank.example', goes: 'prizes.invalid' }, { what: 'not_from_there', domain: 'prizes.invalid' }],
  } },
  { id: 'm10', thread: 't8', ago: 4 * 24 * 60, from: ['Jonna Berg', 'jonna@berg.example'], subject: 'Winter storage, the list', folders: ['f-storage'], text: 'I went through it once more and moved two boats to the back. The list is in the file.', files: [{ index: 2, name: 'winter storage.csv', media: 'text/csv', bytes: 4_100 }] },
  { id: 'm11', thread: 't9', ago: 6 * 24 * 60, from: ['Pat Olsen', 'pat@olsen.example'], subject: LONG, text: 'See below.' },
  { id: 'm12', thread: 't10', ago: 9 * 24 * 60, from: ['Mika Holm', 'mika@holm.example'], subject: 'Thank you!', folders: ['archive'], text: 'That was a very good day. The small one still talks about the crane.' },
];
const SAMS: Written[] = [
  { id: 's1', thread: 'u1', ago: 95, from: ['Ada', 'ada@example.org'], to: ['Sam <sam@sams.example>'], subject: 'Dinner on Saturday', unread: true, text: 'We are eight now. Can you bring the long table?' },
  { id: 's2', thread: 'u2', ago: 26 * 60, from: ['Library', 'books@library.example'], to: ['Sam <sam@sams.example>'], subject: 'Two books are due', bulk: true, text: '"The Shipping News" and one more are due on Monday.' },
];

/** What the driver works out from the messages of a conversation. */
export function threadOf(id: string, all: readonly NodeRecord[], old: Fields = {}): NodeRecord | null {
  const sorted = all.filter((one) => Array.isArray(one.fields.folders)).toSorted((a, b) => Number(a.fields.at) - Number(b.fields.at));
  const last = sorted.at(-1)?.fields;
  if (!last) return null;
  const has = (one: Fields, folder: string) => (one.folders as string[]).includes(folder);
  const set = (field: string) => [...new Set(sorted.flatMap((one) => (one.fields[field] as string[] | undefined) ?? []))].sort();
  const mine = sorted.findLast((one) => one.fields.mine === true);
  const open = sorted.filter((one) => one.fields.mine !== true && Number(one.fields.at) > Number(mine?.fields.at ?? 0));
  const inbox = sorted.some((one) => has(one.fields, 'inbox')) && !old.snoozed;
  const count = (test: (one: Fields) => boolean) => sorted.filter((one) => test(one.fields)).length || null;
  const fields: Fields = {
    subject: String(sorted[0]?.fields.subject ?? '').replace(/^(Re|Fwd): /, ''), at: last.at, start: last.start, count: sorted.length,
    who: [...new Set(sorted.map((one) => (one.fields.mine === true ? 'me' : one.fields.name)))],
    unread: count((one) => one.unread === true), starred: count((one) => one.starred === true) && last.at, files: count((one) => Array.isArray(one.files)),
    folders: set('folders'), labels: set('labels').length > 0 ? set('labels') : null, bulk: last.bulk ?? null, invites: last.invites ?? null,
    inbox: inbox ? Math.max(Number(last.at), Number(old.back ?? 0)) : null, waiting: inbox && last.bulk !== true ? (open[0]?.fields.at ?? null) : null,
    assigned: old.assigned ?? null, snoozed: old.snoozed ?? null, muted: old.muted ?? null, back: old.back ?? null,
  };
  return { kind: 'thread', id, fields: Object.fromEntries(Object.entries(fields).filter(([, value]) => value !== null)) };
}

const pages = new Map<string, Partial<Page>>();

function recordsOf(now: number, all: readonly Written[], address: string, name: string): NodeRecord[] {
  const messages = all.map((one): NodeRecord => {
    if (one.page) pages.set(one.id, one.page.invite ? { ...one.page, invite: { ...one.page.invite, start: { at: now + 5 * HOUR }, end: { at: now + 5 * HOUR + 15 * MINUTE } } } : one.page);
    const fields: Fields = {
      thread: one.thread, at: now - one.ago * MINUTE, name: one.from[0], from: one.from[1], to: one.to ?? [`${name} <${address}>`], ...(one.cc && { cc: one.cc }),
      subject: one.subject, start: one.text.replace(/\s+/g, ' ').slice(0, 160), folders: one.folders ?? ['inbox'], ...(one.labels && { labels: one.labels }),
      ...(one.unread && { unread: true }), ...(one.starred && { starred: true }), ...(one.mine && { mine: true }), ...(one.bulk && { bulk: true }), ...(one.files && { files: one.files }), ...(one.invites && { invites: true }),
      mid: `${one.id}@example`, raw: one.id, whole: one.text,
    };
    return { kind: 'message', id: one.id, fields };
  });
  const threads = [...new Set(all.map((one) => one.thread))].flatMap((id) => threadOf(id, messages.filter((one) => one.fields.thread === id)) ?? []);
  const folder = (id: string, called: string, role = 'other', label = false): NodeRecord => ({ kind: 'folder', id, fields: { name: called, role, ...(label && { label: true }) } });
  const known = new Map(all.filter((one) => !one.mine && !one.bulk).map((one) => [one.from[1], one.from[0]]));
  return [
    ...messages, ...threads,
    folder('inbox', 'Inbox', 'inbox'), folder('archive', 'Archive', 'archive'), folder('sent', 'Sent', 'sent'), folder('spam', 'Spam', 'spam'), folder('trash', 'Trash', 'trash'),
    folder('f-storage', 'Storage'), folder('l-urgent', 'Urgent', 'other', true),
    { kind: 'account', id: 'account', fields: { address, name, user: address, imap_host: 'imap.tidewater.example', imap_port: 993, imap_tls: 'always', smtp_host: 'smtp.tidewater.example', smtp_port: 465, smtp_tls: 'always', state: 'fine', total: messages.length } },
    { kind: 'identity', id: 'i1', fields: { address, name, first: true, signature: `${name}\n${address}` } },
    ...[...known].map(([email, called], i): NodeRecord => ({ kind: 'person', id: `p${i}`, fields: { email, name: called, written: i + 1 } })),
  ];
}

/** What an action changes, about as the real driver does it. */
const act: NonNullable<PlayedDriver['act']> = ({ action, on, input }, cx) => {
  const { records, now, me, newId } = cx;
  const put = (kind: string, id: string, fields: Fields): Change => ({ put: { kind, id, fields: Object.fromEntries(Object.entries(fields).filter(([, value]) => value !== null)) } });
  const drop = (one: NodeRecord): Change => ({ remove: { kind: one.kind, id: one.id } });
  if (on?.kind === 'thread') {
    const ids = [on.id, ...((input.also as string[] | undefined) ?? [])];
    const changes: Change[] = [];
    for (const id of ids) {
      const old = records.find((one) => one.kind === 'thread' && one.id === id);
      if (!old) continue;
      const decided: Fields = { ...old.fields };
      if (action === 'snooze') decided.snoozed = input.until;
      if (action === 'bring_back') { delete decided.snoozed; decided.back = now; }
      if (action === 'assign') decided.assigned = input.who ?? null;
      if (action === 'mute') decided.muted = true;
      if (action === 'unmute') delete decided.muted;
      const all = records.filter((one) => one.kind === 'message' && one.fields.thread === id);
      const newest = all.filter((one) => one.fields.mine !== true).toSorted((a, b) => Number(b.fields.at) - Number(a.fields.at))[0];
      const next = all.map((one) => {
        if (input.only !== undefined && one.id !== input.only) return one;
        const fields: Fields = { ...one.fields };
        const folders = fields.folders as string[];
        const to = (folder: string) => { fields.folders = [...folders.filter((each) => each === 'sent'), folder]; };
        const latest = one === newest || input.only !== undefined;
        if ((action === 'archive' || action === 'mute') && folders.includes('inbox')) to('archive');
        if (action === 'to_inbox' && !folders.includes('sent')) to('inbox');
        if (action === 'trash' || action === 'spam') fields.folders = [action];
        if (action === 'move' && fields.mine !== true) to(String(input.folder));
        if (action === 'read') delete fields.unread;
        if (action === 'unread' && latest) fields.unread = true;
        if (action === 'star' && latest) fields.starred = true;
        if (action === 'unstar') delete fields.starred;
        if (action === 'label') fields.labels = [...new Set([...((fields.labels as string[] | undefined) ?? []).filter((each) => !(input.remove as string[] | undefined)?.includes(each)), ...((input.add as string[] | undefined) ?? [])])];
        if (action === 'delete' && (folders.includes('trash') || folders.includes('spam'))) delete fields.folders;
        return { ...one, fields };
      });
      const thread = threadOf(id, next, decided);
      changes.push(...next.map((one) => put('message', one.id, one.fields)), thread ? put('thread', id, thread.fields) : drop(old));
    }
    return { changes, said: `${action} {subject}`, values: on.fields };
  }
  const waits = (from: Fields, at: number): Change => put('outgoing', newId(), { ...from, state: 'waiting', at, who: me });
  switch (action) {
    case 'save_draft': {
      const id = String(input.id ?? newId());
      const old = records.find((one) => one.kind === 'draft' && one.id === id);
      const { id: _, ...rest } = input;
      return { changes: [put('draft', id, { ...old?.fields, ...rest, changed: now })], reply: { id } };
    }
    case 'answer': {
      if (!on) return {};
      const id = newId();
      const { fields } = on;
      const all = input.how === 'all' ? [...((fields.to as string[] | undefined) ?? []), ...((fields.cc as string[] | undefined) ?? [])].filter((one) => !one.includes('tidewater.example>')) : [];
      const draft = { answers: on.id, how: input.how, quote: true, subject: `${input.how === 'forward' ? 'Fwd' : 'Re'}: ${String(fields.subject).replace(/^(Re|Fwd): /, '')}`, ...(input.how !== 'forward' && { to: [`${String(fields.name)} <${String(fields.from)}>`] }), ...(all.length > 0 && { cc: all }), text: '', changed: now };
      return { changes: [put('draft', id, draft)], reply: { id, draft } };
    }
    case 'drop_draft': return on ? { changes: [drop(on)] } : {};
    case 'send_draft': {
      if (!on) return {};
      if (((on.fields.to as string[] | undefined) ?? []).length === 0) return {};
      const at = Number(input.at ?? now + 10_000);
      const thread = records.find((one) => one.id === on.fields.answers)?.fields.thread;
      return { changes: [drop(on), waits({ ...on.fields, thread: thread ?? null }, at)], said: 'is sending {subject}', values: on.fields, reply: { at } };
    }
    case 'stop': return on ? { changes: [put('outgoing', on.id, { ...on.fields, state: 'stopped' })], said: 'stopped {subject}', values: on.fields } : {};
    case 'retry': return on ? { changes: [put('outgoing', on.id, { ...on.fields, state: 'waiting', at: now, problem: null })], said: 'is sending {subject} again', values: on.fields } : {};
    case 'edit': {
      const id = newId();
      return on ? { changes: [drop(on), put('draft', id, { ...on.fields, changed: now })], said: 'took back {subject}', values: on.fields, reply: { id } } : {};
    }
    case 'choose': {
      const old = records.find((one) => one.kind === 'choices');
      return { changes: [put('choices', 'me', { ...old?.fields, ...input })] };
    }
    case 'add_folder': {
      const id = newId();
      return { changes: [put('folder', id, { name: input.name, role: 'other', ...(input.label === true && { label: true }) })], said: 'added {name}', values: input, reply: { id } };
    }
    case 'save_rule': {
      const { id = newId(), ...rest } = input;
      const old = records.find((one) => one.kind === 'rule' && one.id === id);
      return { changes: [put('rule', String(id), { ...old?.fields, ...rest })], said: 'changed a rule', reply: { id } };
    }
    case 'sender': {
      const old = records.find((one) => one.kind === 'person' && one.fields.email === input.email);
      return { changes: [put('person', old?.id ?? newId(), { ...old?.fields, ...input })], said: 'changed what happens with mail from {email}', values: input };
    }
    case 'remove_rule': case 'remove_identity': case 'remove_folder': return on ? { changes: [drop(on)], said: 'removed {name}', values: on.fields } : {};
    case 'rename_folder': return on ? { changes: [put('folder', on.id, { ...on.fields, name: input.name })], said: 'renamed a folder to {name}', values: input } : {};
    case 'disconnect': case 'connect': {
      const old = records.find((one) => one.kind === 'account');
      const { password, ...rest } = input;
      const no = (field: string, why: string) => Object.assign(new Error(why), { problem: { error: 'bad_input', field, why } });
      // Nobody has heard of the servers of this one.
      if (String(input.address).endsWith('@nowhere.example') && !(input.imap_host && input.smtp_host)) throw no('imap_host', 'the servers of this address could not be found. Please type them in.');
      if (password === 'wrong') throw no('password', 'The password was not accepted.');
      return { changes: [put('account', 'account', { ...old?.fields, ...rest, user: input.address ?? old?.fields.user, state: action === 'connect' ? 'fine' : 'away' })], said: `${action}ed {address}`, values: old?.fields ?? input };
    }
    default: return {};
  }
};

const read = (path: string, { records }: Acting): string | undefined => {
  const [id, name] = path.split('/');
  const message = records.find((one) => one.kind === 'message' && one.id === id);
  if (!message || !/^page(-\d+)?\.json$/.test(name ?? '')) return undefined;
  return JSON.stringify({ text: String(message.fields.whole ?? message.fields.start), ...pages.get(id ?? '') });
};

export const mail: PlayedDriver = { manifest: manifest as unknown as Manifest, act, read };

/** Conversations by the thousand, for seeing whether a long list stays quick. */
export function many(now: number, count: number): NodeRecord[] {
  const names = ['Noor Aziz', 'Mika Holm', 'Milo Brandt', 'Harbor office', 'Jonna Berg', 'Pat Olsen'];
  const about = ['Booking for the weekend', 'The small boat', 'Invoice', 'A question about the jetty', 'Lost: one blue hat', 'Weather on Sunday'];
  return Array.from({ length: count }, (_, i): NodeRecord => {
    const at = now - i * 17 * MINUTE;
    return { kind: 'thread', id: `x${i}`, fields: { subject: `${about[(i * 5) % about.length]} ${count - i}`, at, inbox: at, who: [names[(i * 7) % names.length]], start: 'Hello, I wanted to ask', count: 1, folders: ['inbox'], ...(i % 9 === 0 && { unread: 1 }) } };
  });
}

/** Two lists of tasks as people make them: one that keeps a day under a name of
 * its own, and one that keeps a moment. */
const LISTS: PlayedDriver[] = [['days', 'deadline', 'date'], ['moments', 'due', 'time']].map(([id, due, holds]) => ({
  manifest: {
    id, version: '0', contract: 0,
    kinds: [{
      id, name: 'List', backing: 'owned', sync: 'records', extensions: [], actions: [], activity: [], runners: [], notices: [], live: [], defined_by: null,
      records: [{ id: 'row', personal: false, file: null, fields: [['title', 'text'], ['done', 'bool'], [due, holds]].map(([field, what]) => ({ id: field, name: field, holds: what, required: field === 'title', indexed: false, worked_out: false })) }],
      provides: [{ shape: 'tasks', record: 'row', fields: { title: 'title', done: 'done', due } }],
    }],
  } as unknown as Manifest,
}));

const OLD: Written[] = [
  { id: 'o1', thread: 'v1', ago: 900 * 24 * 60, from: ['Ada', 'ada@example.org'], to: ['Sam <sam@old.example>'], subject: 'The first boat', folders: ['archive'], labels: ['l-boats'], text: 'It floats. I did not expect that.' },
  { id: 'o2', thread: 'v1', ago: 899 * 24 * 60, from: ['Sam', 'sam@old.example'], to: ['Ada <ada@example.org>'], mine: true, folders: ['sent'], subject: 'Re: The first boat', text: 'Me neither.' },
];

/** An inbox that keeps what came out of another service, and has no address. */
const kept = (now: number): NodeRecord[] => [
  ...recordsOf(now, OLD, 'sam@old.example', 'Sam').filter((one) => !['account', 'identity'].includes(one.kind)).map((one) => (one.kind === 'message' ? { ...one, fields: { ...one.fields, brought: 'b1' } } : one)),
  { kind: 'folder', id: 'l-boats', fields: { name: 'Boats', role: 'other', label: true } },
  { kind: 'brought', id: 'b1', fields: { source: 'Google', who: 'sam', at: now - 3 * DAY, count: 12_408 } },
];

/** An inbox with addresses on a domain that is kept here: no account, and one letter
 * that our own server did not believe. */
function ownOf(now: number): NodeRecord[] {
  const letters: Written[] = [
    { id: 'b1', thread: 'v1', ago: 40, from: ['Kim Sato', 'kim@yard.example'], subject: 'The mast is on the truck', unread: true, text: 'It arrives on Friday at eight. Can somebody be at the crane?' },
    { id: 'b2', thread: 'v2', ago: 3 * 60, from: ['Harbor bank', 'service@harbor-bank.example'], subject: 'Confirm your payment', folders: ['spam'], unread: true, text: 'Please confirm the payment of 4,200 today.' },
  ];
  const all = recordsOf(now, letters, 'boats@tidewater.example', 'Boats').filter((one) => one.kind !== 'account' && one.kind !== 'identity');
  const bank = all.find((one) => one.id === 'b2');
  if (bank) bank.fields = { ...bank.fields, came_to: 'boats@tidewater.example', doubt: 'It is not from harbor-bank.example, whatever it says' };
  const identity = (id: string, address: string, first = false): NodeRecord => ({ kind: 'identity', id, fields: { address, own: true, ...(first && { first: true }) } });
  const out: NodeRecord = { kind: 'outgoing', id: 'o9', fields: { state: 'waiting', at: now + 50 * MINUTE, to: ['kim@yard.example', 'pat@olsen.example'], subject: 'Re: The mast is on the truck', text: 'We are there at eight.', who: 'sam', some: true, left: ['pat@olsen.example'], problem: 'We do not know you yet. Come again later.', tries: 4, thread: 'v1', answers: 'b1', how: 'all' } };
  return [...all, identity('i1', 'boats@tidewater.example', true), identity('i2', 'support@tidewater.example'), out];
}

/** Puts the mail into the made-up organization, and with `tasks` two lists that
 * a message can become a task in. With `own` there is an inbox without an account,
 * and with `old` one that only keeps what was brought in. */
export function withMail(world: World, { now, big = 0, tasks = false, own = false, old = false }: { now: number; big?: number; tasks?: boolean; own?: boolean; old?: boolean }): World {
  const support = recordsOf(now, SUPPORT, 'support@tidewater.example', 'Tidewater');
  const assigned = support.find((one) => one.id === 't4');
  if (assigned) assigned.fields = { ...assigned.fields, assigned: 'lee' };
  const later = support.find((one) => one.id === 't9');
  if (later) { const { inbox: _, waiting: __, ...rest } = later.fields as Fields; later.fields = { ...rest, snoozed: now + 2 * DAY } as NodeRecord['fields']; }
  support.push({ kind: 'outgoing', id: 'o1', fields: { state: 'waiting', at: now + 45_000, to: ['Mika Holm <mika@holm.example>'], subject: 'Re: Two bookings, one boat', text: 'Hello Mika,\n\nI removed the second one. The first stays: Friday, 14:00, the small boat.', who: 'claude', through: 'Claude', ai: true, thread: 't2', answers: 'm4', how: 'reply' } });
  support.push({ kind: 'rule', id: 'r1', fields: { name: 'Shops', if_from: 'ropesail', labels: ['l-urgent'], read: true } });
  const nodes = world.nodes.map((one) => (one.id === 'support' ? { ...one, records: support, status: undefined } : one));
  return {
    ...world,
    drivers: [...world.drivers.filter((one) => one.manifest.id !== 'mail'), mail, ...(tasks ? LISTS : [])],
    nodes: [
      ...nodes,
      { id: 'sams-mail', name: 'mail', kind: 'inbox', parent: 'sam', by: 'sam', at: now - 95 * MINUTE, shares: { lee: { level: 'read' as const, only_here: false, until: null } }, records: recordsOf(now, SAMS, 'sam@sams.example', 'Sam'), status: { health: 'fine' as const, stats: [{ id: 'unread', name: 'Unread', count: 1 }] } },
      ...(own ? [{ id: 'own-mail', name: 'boats', kind: 'inbox', parent: 'sam', by: 'sam', at: now, records: ownOf(now), status: { health: 'fine' as const, stats: [] } }] : []),
      ...(tasks ? [{ id: 'by-day', name: 'Harbor work', kind: 'days', parent: 'projects', by: 'sam', at: now }, { id: 'by-time', name: 'Today', kind: 'moments', parent: 'projects', by: 'sam', at: now }] : []),
      ...(old ? [{ id: 'old-mail', name: 'old mail', kind: 'inbox', parent: 'sam', by: 'sam', at: now, records: kept(now), status: { health: 'fine' as const, stats: [] } }] : []),
      ...(big > 0 ? [{ id: 'big-mail', name: 'ten years', kind: 'inbox', parent: 'sam', by: 'sam', at: now, records: many(now, big), status: { health: 'fine' as const, stats: [] } }] : []),
    ].map((one): Seed => (one.id === 'support' ? { ...one, status: { health: 'fine' as const, stats: [{ id: 'unread', name: 'Unread', count: 3 }, { id: 'waiting', name: 'Waiting for an answer', count: 4 }] } } : one)),
  };
}

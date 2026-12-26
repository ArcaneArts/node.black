// What an app may ask for, and what that is in the language of node.black. The
// page asks this before anything leaves it, and never passes on what an app
// wrote: every request is put together here, from what is on these lists.
//
// These are lists of what is allowed. A kind nobody thought of cannot be used at
// all. Whoever adds one decides whether an app may, and until then nobody has to
// remember to forbid it.

import type { ActionDef, Entry, Holds, Kind } from '@node-black/client';

/** A place the person agreed to. */
export interface Place {
  /** `node:k29x`. Found by the page and never by the app. */
  ref: string;
  kind: string;
  may: 'read' | 'write';
}

/** A request that was not passed on. */
export class No extends Error {}

type Input = Readonly<Record<string, unknown>>;
/** An operation from the one list, with its input. */
export interface Request {
  op: 'query' | 'call' | 'read' | 'list';
  input: Record<string, unknown>;
}

/** The kinds of place an app can use. `look.rs` has the same ones, for trying it on
 * the server. Not here, whatever a person says to the question: accounts, letters
 * and private conversations, because they are nobody else's business. Other apps
 * and automations, because an app that can change those would get what was agreed
 * to for them. */
export const USABLE = ['calendar', 'channel', 'file', 'folder', 'note', 'repository', 'table'] as const;
/** For the ones that people try, in better words than for the others. */
const NEVER: Readonly<Record<string, string>> = {
  user: "somebody's own folder", inbox: 'mail', direct: 'private messages', applet: 'another app', automation: 'an automation',
};

/** Who is here, to keep an app out of what is not for it. */
export interface Known {
  me: string;
  users: ReadonlySet<string>;
  /** The top, and the folder with everybody in it. */
  top: string | undefined;
  avatars: string | undefined;
}

/** Why an app cannot use a place, whoever agrees, or nothing if it can. */
export function whyNot(entry: Entry | undefined, { me, users, top, avatars }: Known): string | undefined {
  if (!entry || entry.level === null || entry.trashed) return 'Not here, or closed to you';
  if (!(USABLE as readonly string[]).includes(entry.kind)) return `An app cannot use ${Object.hasOwn(NEVER, entry.kind) ? NEVER[entry.kind] : 'this'}`;
  if (entry.ref === top || entry.ref === avatars) return 'An app cannot use everything at once';
  // The ID of somebody's own folder is their ID.
  if (entry.above.some((one) => one.ref !== `node:${me}` && users.has(one.ref.replace(/^node:/, '')))) return "An app cannot use somebody else's folder";
  return undefined;
}

const MOST_ROWS = 1000;
const MOST_FILES = 500;
/** One change with everything in it. Larger ones are for an import. */
const LARGEST = 100_000;

/** What can be done in a place with Write, by its kind. Rows, events, lines and
 * messages. Not here: columns, rules and views of a table, because a rule goes on
 * working when the app is closed. Guests, subscriptions and files of a calendar,
 * because those send something out or bring something in. */
const ACTIONS: Readonly<Record<string, readonly string[]>> = {
  table: ['add', 'add_many', 'set', 'change', 'move', 'done', 'copy', 'archive', 'remove'],
  calendar: ['add', 'change', 'move', 'remove'],
  note: ['add', 'tick', 'replace'],
  channel: ['send'],
};
/** Input that reaches somebody outside, whatever else it says. */
const OUTSIDE: Readonly<Record<string, readonly string[]>> = {
  calendar: ['guests', 'optional', 'before'],
};
/** For words such as "add rows" on the page that asks the person. */
export const canChange = (kind: string): boolean => Object.hasOwn(ACTIONS, kind);

const some = (input: Input, names: readonly string[]): Record<string, unknown> => Object.fromEntries(names.filter((name) => input[name] !== undefined && input[name] !== null).map((name) => [name, input[name]]));
const limited = (limit: unknown, most: number, usual: number): number => (typeof limit === 'number' && limit >= 1 ? Math.min(Math.floor(limit), most) : usual);
/** The calendar stops where a day begins. People mean until it is over. */
const after = (to: unknown): unknown => {
  const [, year, month, day] = /^(\d{4})-(\d\d)-(\d\d)$/.exec(String(to)) ?? [];
  return year === undefined ? to : new Date(Date.UTC(Number(year), Number(month) - 1, Number(day) + 1)).toISOString().slice(0, 10);
};
const nameIn = (place: Place): string => `This is a ${place.kind}`;

/** What it takes to look at something in a place. */
export function lookIn(place: Place, what: string, given: unknown): Request {
  const input = (typeof given === 'object' && given !== null ? given : {}) as Input;
  if (JSON.stringify(input).length > LARGEST) throw new No('This is too much for one question.');
  const { ref } = place;
  switch (what) {
    case 'rows':
      if (place.kind !== 'table') throw new No(`${nameIn(place)}, and useRows is for a table.`);
      return { op: 'call', input: { ref, action: 'look', input: { ...some(input, ['view', 'filter', 'sort', 'search', 'archived']), limit: limited(input['limit'], MOST_ROWS, MOST_ROWS) } } };
    case 'events':
      if (place.kind !== 'calendar') throw new No(`${nameIn(place)}, and useEvents is for a calendar.`);
      return { op: 'call', input: { ref, action: 'look', input: { ...some(input, ['from', 'text']), ...(input['to'] !== undefined && { to: after(input['to']) }), limit: limited(input['limit'], MOST_ROWS, MOST_ROWS) } } };
    case 'records': {
      const { type } = input;
      // Names with an underscore in front are the core's own, such as comments.
      if (typeof type !== 'string' || !/^[a-z][a-z0-9_]*$/.test(type)) throw new No('Say which type of record. node_describe lists them.');
      return { op: 'query', input: { ref, query: { kind: type, only: Array.isArray(input['only']) ? input['only'] : [], sort: Array.isArray(input['sort']) ? input['sort'] : [], limit: limited(input['limit'], MOST_ROWS, MOST_ROWS) } } };
    }
    case 'text':
      if (place.kind === 'folder') throw new No('This is a folder. Name the file itself in `uses`.');
      return { op: 'read', input: { ref } };
    case 'inside':
      if (place.kind !== 'folder') throw new No(`${nameIn(place)}, and useInside is for a folder.`);
      return { op: 'list', input: { ref, limit: limited(input['limit'], MOST_FILES, MOST_FILES) } };
    default: throw new No(`There is nothing called ${what}.`);
  }
}

/** What some page of ours would turn into a link: an address written out, one in
 * Markdown that leads out of node.black, and one without its beginning. Somebody
 * who presses a link sends everything in it to wherever it leads. A mail address is
 * one as well.
 *
 * This runs on the page around the app, on whatever the app sends. So no part of it
 * may go over the same letters again and again. */
const LINK = /[a-z0-9+.-]:\/\/|\bwww\.|\bmailto:|\btel:|\]\s*\((?!\s*<?node:)|\]\s*\[|^[ \t>]*\[[^\]\n]*\]:|(?:^|[\s(<"'])\/\/[\w-]+\.|[^\s@<>()[\]"',;]@(?:[\w-]+\.)+[a-z]|<[^\s<>@]+@[^\s<>]+>/im;

export const NO_LINKS = 'An app cannot write web or mail addresses, because a link can carry something out.';

/** Whether there is a link anywhere in what an app wants to write, or a value for
 * a column whose values are links. */
export function hasLink(value: unknown, columns: ReadonlySet<string> = new Set()): boolean {
  if (typeof value === 'string') return LINK.test(value.normalize('NFKC'));
  if (Array.isArray(value)) return value.some((one) => hasLink(one, columns));
  if (typeof value !== 'object' || value === null) return false;
  return Object.entries(value).some(([name, one]) => LINK.test(name) || (columns.has(name.trim().toLowerCase()) && one !== null && one !== '') || hasLink(one, columns));
}

/** Whether anything in a message calls everybody. An `@` can also be written as
 * `&#64;` there. */
const callsAll = (value: unknown): boolean => {
  if (typeof value === 'string') return /@\s*(?:everyone|channel|here)|&(?:#|commat)/i.test(value.normalize('NFKC'));
  return typeof value === 'object' && value !== null && Object.values(value).some(callsAll);
};

/** Every link in a text, each with everything that belongs to it. */
const linksIn = (text: string): string[] => [...text.normalize('NFKC').matchAll(new RegExp(`\\S{0,200}?(?:${LINK.source})\\S*`, 'gim'))].map(([one]) => one);

/** Whether there is a link in a text that was not there before. An app can write one
 * half of it, and then the other. */
export function addsLink(before: string, after: string): boolean {
  const had = new Set(linksIn(before));
  return linksIn(after).some((one) => !had.has(one));
}

/** What a note says after its words were replaced. */
export function replaced(text: string, { old, new: to = '', all }: Input): string {
  const [from, into] = [String(old), String(to ?? '')];
  return all === true ? text.replaceAll(from, () => into) : text.replace(from, () => into);
}

const inside = (holds: Holds): Holds => (typeof holds === 'object' && 'many' in holds ? inside(holds.many) : holds);

/** Why a value does not fit a field, for what is certain. Anything else is up to
 * the server. */
function misfit(name: string, holds: Holds, value: unknown): string | undefined {
  if (value === null || value === '') return undefined;
  if (holds === 'number') return typeof value === 'number' ? undefined : `${name} takes a number, and not ${JSON.stringify(value)}.`;
  if (holds === 'bool') return typeof value === 'boolean' ? undefined : `${name} takes true or false.`;
  if (holds === 'date') return typeof value === 'string' && /^\d{4}-\d\d-\d\d$/.test(value) ? undefined : `${name} takes a day such as 2026-12-24.`;
  if (typeof holds === 'object' && 'one_of' in holds) return holds.one_of.includes(value as string) ? undefined : `${name} takes one of ${[...new Map(holds.one_of.map((one) => [one.toLowerCase(), one] as const).toReversed()).values()].toReversed().join(', ')}, and not ${JSON.stringify(value)}.`;
  if (typeof holds === 'object' && 'many' in holds) return Array.isArray(value) ? value.map((one) => misfit(name, holds.many, one)).find((one) => one !== undefined) : `${name} takes a list.`;
  return undefined;
}

/** What it takes to change something in a place. `kind` is what the node says of
 * itself right now, with the columns people gave a table, and `links` are those
 * columns that hold addresses, by ID and by name. */
export function doIn(place: Place, kind: Kind, action: unknown, given: unknown, on: unknown, links?: ReadonlySet<string>): Request {
  if (place.may !== 'write') throw new No('The app was only given Read here.');
  const all = Object.hasOwn(ACTIONS, place.kind) ? (ACTIONS[place.kind] as readonly string[]) : [];
  if (all.length === 0) throw new No(`An app can read a ${place.kind} and not change it.`);
  if (typeof action !== 'string' || !all.includes(action)) throw new No(`An app cannot use ${String(action)} here. There are ${all.join(', ')}.`);
  const def = kind.actions.find((one: ActionDef) => one.id === action);
  if (kind.id !== place.kind || !def || def.needs === 'admin' || def.undo === 'never') throw new No(`An app cannot use ${action} here.`);
  if (given !== undefined && given !== null && (typeof given !== 'object' || Array.isArray(given))) throw new No('What the action takes has to be an object.');
  const input: Record<string, unknown> = {};
  for (const [name, value] of Object.entries((given ?? {}) as Input)) {
    if (value === undefined) continue;
    if (Object.hasOwn(OUTSIDE, place.kind) && (OUTSIDE[place.kind] as readonly string[]).includes(name)) throw new No(`An app cannot send ${name}. That would write to people outside.`);
    const field = def.input.find((one) => one.id === name);
    if (!field) throw new No(`${action} takes no ${name}. There are ${def.input.map((one) => one.id).join(', ')}.`);
    const holds = inside(field.holds);
    // A ref to any file the person can open would be turned into that file.
    if (holds === 'blob' || holds === 'secret') throw new No(`An app cannot send files or keys, and ${name} is one.`);
    const wrong = misfit(name, field.holds, value);
    if (wrong) throw new No(wrong);
    input[name] = value;
  }
  if (JSON.stringify(input).length > LARGEST) throw new No('This is too much for one change.');
  if (hasLink(input, links)) throw new No(NO_LINKS);
  if (place.kind === 'channel' && callsAll(input)) throw new No('An app cannot call everyone in a channel.');
  if (on !== undefined && on !== null && typeof on !== 'string') throw new No('`on` is the ID of one thing.');
  if (def.on && !on) throw new No(`Say which ${def.on}, by its ID, after the input.`);
  return { op: 'call', input: { ref: place.ref, action, input, ...(def.on && { on }) } };
}

/** An event with guests tells them when it changes, also those outside. */
export const tellsGuests = (place: Place, action: string): boolean => place.kind === 'calendar' && action !== 'add';

/** What an app gets of an answer. Only what it has a use for: no hashes, no
 * folders above, nobody's address. */
export function given(what: string, answer: unknown): unknown {
  const it = answer as Record<string, any>;
  switch (what) {
    case 'rows': return { rows: it['reply'].rows, fields: it['reply'].fields ?? [], count: it['reply'].count ?? 0 };
    case 'events': return { events: it['reply'].events };
    case 'records': return { records: (it['items'] ?? it['records'] ?? []).map((one: { id: string; fields: object }) => ({ ...one.fields, id: one.id })) };
    case 'text': {
      if (typeof it['text'] !== 'string') throw new No('This is no text, or a very long one.');
      return { text: it['text'] };
    }
    case 'inside': return { files: (it['items'] as Record<string, unknown>[]).filter((one) => one['level'] !== null).map((one) => ({ id: String(one['ref']), name: one['name'], kind: one['kind'], changed: one['changed'] ?? null, bytes: one['bytes'] ?? null })) };
    default: return null;
  }
}

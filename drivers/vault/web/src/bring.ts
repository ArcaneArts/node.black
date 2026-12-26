// What other password managers write, as entries. It is read in the browser, so
// nothing of it goes to the server in the open. What has no place of its own
// becomes a field, and what is left out is counted and said.

import { variablesIn } from '@node-black/app/variables';
import type { Entry, Extra } from './entries.ts';
import { hostOf } from './entries.ts';
import { readCodes } from './codes.ts';

export interface Brought {
  /** Who wrote it, as far as that is known. */
  from: string;
  entries: Entry[];
  /** What is not in there, in words, with how often. */
  left: { what: string; many: number }[];
}

export class Unread extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'Unread';
  }
}

export function read(name: string, text: string): Brought {
  const { from, entries, left } = readAs(name, text);
  const fit = entries.flatMap((one) => fitted(one) ?? []);
  return { from, entries: fit, left: [...left, ...counted([['entries that are too large', entries.length - fit.length]])] };
}

/** The most that the driver takes, as in `src/entry.rs`. */
const MOST = { title: 500, user: 500, section: 100, address: 4000, fields: 200, name: 500, variable: 200, bytes: 256 * 1024 };
/** An entry the way the driver takes it, or one of them would keep all the others
 * out. What is too long for its place is cut there, and whole in a field. */
function fitted(entry: Entry): Entry | undefined {
  const more: Extra[] = [];
  const cut = (text: string, most: number) => { const letters = text.length > most ? [...text] : []; return letters.length > most ? letters.slice(0, most).join('') : text; };
  const place = (name: 'title' | 'user' | 'section') => { const all = entry[name] ?? ''; const short = cut(all, MOST[name]); if (short !== all) more.push({ name: `All of the ${name === 'user' ? 'user name' : name}`, value: all, hidden: true }); return short; };
  const [title, user, section, addresses] = [place('title'), place('user'), place('section'), entry.addresses ?? []];
  const good = addresses.filter((one, i) => i < MOST.fields && cut(one, MOST.address) === one);
  if (good.length < addresses.length) more.push({ name: 'Other addresses', value: addresses.filter((one) => !good.includes(one)).join('\n'), hidden: true });
  const all = [...(entry.fields ?? []), ...more].map((one) => ({ ...one, name: cut(one.name, MOST.name) }));
  const fields = all.length <= MOST.fields ? all : [...all.slice(0, MOST.fields - 1), { name: 'Other fields', value: all.slice(MOST.fields - 1).map((one) => `${one.name}: ${one.value}`).join('\n'), hidden: true }];
  const fit: Entry = { ...entry, title, ...(user && { user }), ...(section && { section }), ...(good.length < addresses.length && { addresses: good }), ...(fields.length > 0 && { fields }) };
  const isName = entry.sort !== 'variable' || title.length <= MOST.variable;
  return isName && new TextEncoder().encode(JSON.stringify(fit)).length <= MOST.bytes ? fit : undefined;
}

function readAs(name: string, text: string): Brought {
  const plain = text.replace(/^\uFEFF/, '');
  if (/^\s*[{[]/.test(plain)) return fromJson(plain);
  if (/\.env$|^\.env/i.test(name) || !/[,;\t]/.test(plain.split(/\r?\n/, 1)[0] ?? '')) {
    const all = variablesIn(plain);
    if (all.length > 0) return { from: 'a .env file', entries: all.filter((one) => !one.over).map((one) => ({ sort: 'variable', title: one.name, value: one.value })), left: counted([['variables that a later one replaces', all.filter((one) => one.over).length]]) };
    if (/\.env/i.test(name)) throw new Unread('There are no variables in this file');
  }
  return fromCsv(plain);
}

const counted = (all: readonly (readonly [string, number])[]): Brought['left'] => all.flatMap(([what, many]) => (many > 0 ? [{ what, many }] : []));

/** Something else than a secret for codes stays, and is no code. */
function withCode(entry: Entry, secret: string): Entry {
  if (!secret) return entry;
  try {
    readCodes(secret);
    return { ...entry, totp: secret };
  } catch {
    return { ...entry, fields: [...(entry.fields ?? []), { name: 'One-time code', value: secret, hidden: true }] };
  }
}

// CSV.

/** Rows and cells, with quotes, and line breaks inside of them. */
export function cellsOf(text: string): string[][] {
  const head = text.split(/\r?\n/, 1)[0] ?? '';
  const between = [',', ';', '\t'].toSorted((a, b) => head.split(b).length - head.split(a).length)[0] ?? ',';
  const rows: string[][] = [];
  let [row, cell, quoted]: [string[], string, boolean] = [[], '', false];
  const end = () => { row.push(cell); cell = ''; };
  for (let i = 0; i < text.length; i++) {
    const letter = text[i] ?? '';
    if (quoted) {
      if (letter !== '"') cell += letter;
      else if (text[i + 1] === '"') { cell += '"'; i++; } else quoted = false;
    } else if (letter === '"' && cell === '') quoted = true;
    else if (letter === between) end();
    else if (letter === '\n' || letter === '\r') {
      if (letter === '\r' && text[i + 1] === '\n') i++;
      end();
      rows.push(row);
      row = [];
    } else cell += letter;
  }
  if (quoted) throw new Unread('This file ends in the middle of a value');
  if (cell || row.length > 0) { end(); rows.push(row); }
  return rows.filter((one) => one.some((it) => it !== ''));
}

type Place = 'title' | 'address' | 'user' | 'password' | 'totp' | 'notes' | 'section' | 'kind' | 'fields' | 'skip';
const PLACES: Readonly<Record<string, Place>> = {
  title: 'title', name: 'title',
  url: 'address', urls: 'address', website: 'address', 'login uri': 'address', login_uri: 'address', 'web site': 'address',
  username: 'user', 'user name': 'user', user: 'user', login_username: 'user', login: 'user', email: 'user',
  password: 'password', login_password: 'password',
  otpauth: 'totp', totp: 'totp', login_totp: 'totp', 'one-time password': 'totp', otp: 'totp', 'verification code': 'totp',
  note: 'notes', notes: 'notes', extra: 'notes', comment: 'notes',
  folder: 'section', grouping: 'section', group: 'section', tags: 'section', type: 'kind', fields: 'fields',
  // About the other program, and not about the entry.
  favorite: 'skip', 'favorite status': 'skip', fav: 'skip', archived: 'skip', 'archived status': 'skip', reprompt: 'skip', guid: 'skip', httprealm: 'skip', formactionorigin: 'skip', timecreated: 'skip', timelastused: 'skip', timepasswordchanged: 'skip', collections: 'skip',
};
const WHO: readonly [string, readonly string[]][] = [
  ['Bitwarden', ['login_uri', 'login_password']], ['1Password', ['title', 'otpauth', 'favorite']], ['1Password', ['title', 'one-time password']],
  ['Apple Passwords', ['title', 'url', 'username', 'password', 'otpauth']], ['Firefox', ['guid', 'httprealm']], ['Chrome or Edge', ['name', 'url', 'username', 'password']],
];

function fromCsv(text: string): Brought {
  const [head = [], ...rows] = cellsOf(text);
  const names = head.map((one) => one.trim().toLowerCase());
  const places = names.map((one) => (Object.hasOwn(PLACES, one) ? PLACES[one] : undefined));
  if (!places.includes('password')) throw new Unread('There is no column for passwords in this file. Export it as CSV, with a line of names at the top');
  const from = WHO.find(([, all]) => all.every((one) => names.includes(one)))?.[0] ?? 'a CSV file';
  let [empty, skipped] = [0, 0];
  const entries = rows.flatMap((cells): Entry[] => {
    const got = (place: Place) => places.flatMap((one, i) => (one === place && cells[i] ? [cells[i]] : []));
    // Bitwarden puts several in one, with commas between.
    const addresses = got('address').flatMap((one) => one.split(/,(?=[a-z][\w+.-]*:)|\n/i)).map((one) => one.trim()).filter(Boolean);
    const [password = '', user = '', notes = '', secret = '', section = ''] = [got('password')[0], got('user')[0], got('notes').join('\n\n'), got('totp')[0], got('section')[0]];
    // A line may have more cells than the first one has names.
    const others = cells.flatMap((_, i): Extra[] => (places[i] === undefined && cells[i] ? [{ name: head[i]?.trim() || `Column ${i + 1}`, value: cells[i], hidden: true }] : []));
    const inside = got('fields').flatMap((one) => one.split('\n')).flatMap((line): Extra[] => { const at = line.indexOf(': '); return line.trim() ? [{ name: at > 0 ? line.slice(0, at) : 'Field', value: at > 0 ? line.slice(at + 2) : line, hidden: true }] : []; });
    const extra = [...inside, ...others];
    skipped += places.some((place, i) => place === 'skip' && /^(?:1|true|yes)$/i.test(cells[i] ?? '')) ? 1 : 0;
    const title = got('title')[0] || (addresses[0] && hostOf(addresses[0])) || user;
    if (!title && !password && !notes) { empty += 1; return []; }
    const isNote = got('kind')[0]?.toLowerCase() === 'note' || (!password && !user && !secret && addresses.length === 0 && notes !== '');
    return [withCode({ sort: isNote ? 'note' : 'login', title: title || 'Without a name', section, user, addresses, password, notes, ...(extra.length > 0 && { fields: extra }) }, secret)];
  });
  return { from, entries, left: counted([['empty lines', empty], ['marks such as favorite', skipped]]) };
}

// JSON of Bitwarden.

type Json = Readonly<Record<string, unknown>>;
const isJson = (value: unknown): value is Json => typeof value === 'object' && value !== null && !Array.isArray(value);
const list = (value: unknown): Json[] => (Array.isArray(value) ? value.filter(isJson) : []);
const said = (value: unknown): string => (typeof value === 'string' ? value : typeof value === 'number' || typeof value === 'boolean' ? String(value) : '');
/** `cardholderName` as `Cardholder name`. */
const words = (name: string): string => { const spaced = name.replace(/([a-z\d])([A-Z])/g, '$1 $2').toLowerCase(); return spaced.charAt(0).toUpperCase() + spaced.slice(1); };

function fromJson(text: string): Brought {
  let all: unknown;
  try {
    all = JSON.parse(text);
  } catch {
    throw new Unread('This file is damaged, or not all of it is here');
  }
  if (!isJson(all) || (!Array.isArray(all.items) && all.encrypted !== true)) throw new Unread('This is not a file from Bitwarden. Other programs can export a CSV');
  if (all.encrypted === true) throw new Unread('This export is encrypted. Export it from Bitwarden again as .json without encryption, and remove that file afterwards');
  const folders = new Map([...list(all.folders), ...list(all.collections)].map((one) => [said(one.id), said(one.name)]));
  let [old, gone] = [0, 0];
  const entries = list(all.items).flatMap((item): Entry[] => {
    if (item.deletedDate) { gone += 1; return []; }
    old += list(item.passwordHistory).length;
    const login = isJson(item.login) ? item.login : {};
    const more = [item.card, item.identity, item.sshKey].filter(isJson).flatMap((one) => Object.entries(one)).flatMap(([name, value]): Extra[] => (said(value) ? [{ name: words(name), value: said(value), hidden: true }] : []));
    const fields = [...list(item.fields).flatMap((one): Extra[] => (one.type === 3 || (!said(one.name) && !said(one.value)) ? [] : [{ name: said(one.name) || 'Field', value: said(one.value), hidden: one.type === 1 }])), ...more];
    const keys = list(login.fido2Credentials).map((one) => ({ site: said(one.rpId), ...one }));
    const base = { title: said(item.name) || 'Without a name', section: folders.get(said(item.folderId)) ?? folders.get(said(Array.isArray(item.collectionIds) ? item.collectionIds[0] : '')) ?? '', user: said(login.username) };
    const [first, ...others] = keys;
    const password = said(login.password);
    const main = withCode({
      ...base, sort: first && !password ? 'passkey' : isJson(item.login) || item.type === 1 ? 'login' : 'note', password, notes: said(item.notes),
      addresses: list(login.uris).map((one) => said(one.uri)).filter(Boolean), ...(fields.length > 0 && { fields }), ...(first && { passkey: first }),
    }, said(login.totp));
    return [main, ...others.map((passkey): Entry => ({ ...base, sort: 'passkey', passkey }))];
  });
  return { from: 'Bitwarden', entries, left: counted([['earlier passwords', old], ['entries from its trash', gone]]) };
}

// And out again.

export type As = 'bitwarden' | 'csv' | 'env';

const cell = (text: string): string => (/[",\r\n]|^\s|\s$/.test(text) ? `"${text.replaceAll('"', '""')}"` : text);
/** The columns that Apple, 1Password and most others read. */
export function toCsv(entries: readonly Entry[]): string {
  const line = (cells: readonly (string | undefined)[]) => `${cells.map((one) => cell(one ?? '')).join(',')}\r\n`;
  const notes = (one: Entry) => [one.notes, ...(one.fields ?? []).map((field) => `${field.name}: ${field.value}`)].filter(Boolean).join('\n');
  return line(['Title', 'URL', 'Username', 'Password', 'Notes', 'OTPAuth']) + entries.map((one) => line([one.title, one.addresses?.[0], one.user, one.password ?? one.value, notes(one), one.totp])).join('');
}

/** What Bitwarden writes, with everything in it. */
export function toBitwarden(entries: readonly Entry[], newId: () => string): string {
  const uuid = () => newId().replace(/^(.{8})(.{4}).(.{3}).(.{3})(.{12}).*$/, '$1-$2-4$3-8$4-$5');
  const folders = new Map([...new Set(entries.flatMap((one) => (one.section ? [one.section] : [])))].map((name) => [name, uuid()]));
  const items = entries.map((one) => {
    const isLogin = one.sort === 'login' || one.sort === 'passkey';
    const { site, ...key } = one.passkey ?? {};
    void site;
    const fields = [...(one.fields ?? []), ...(one.sort === 'variable' ? [{ name: one.title, value: one.value ?? '', hidden: true }] : [])];
    return {
      id: uuid(), organizationId: null, folderId: folders.get(one.section ?? '') ?? null, type: isLogin ? 1 : 2, reprompt: 0, name: one.title, notes: one.notes || null, favorite: false,
      fields: fields.map((field) => ({ name: field.name, value: field.value, type: field.hidden ? 1 : 0, linkedId: null })),
      ...(isLogin ? { login: { fido2Credentials: one.passkey ? [key] : [], uris: (one.addresses ?? []).map((uri) => ({ match: null, uri })), username: one.user || null, password: one.password || null, totp: one.totp || null } } : { secureNote: { type: 0 } }),
      collectionIds: null,
    };
  });
  return `${JSON.stringify({ encrypted: false, folders: [...folders].map(([name, id]) => ({ id, name })), items }, null, 2)}\n`;
}

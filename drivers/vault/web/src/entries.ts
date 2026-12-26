// What is in a vault. The driver has the same in `src/entry.rs`: what is seen once
// the vault is open, and what is hidden until somebody asks for it. For a vault
// that is encrypted end to end, the two parts are made here.

export const SORTS = ['login', 'passkey', 'note', 'variable'] as const;
export type Sort = (typeof SORTS)[number];
export const isSort = (text: string): text is Sort => (SORTS as readonly string[]).includes(text);

export interface Extra {
  name: string;
  value: string;
  hidden: boolean;
}

/** All of an entry. */
export interface Entry {
  sort: Sort;
  title: string;
  section?: string | undefined;
  user?: string | undefined;
  addresses?: readonly string[] | undefined;
  password?: string | undefined;
  /** The secret of the authenticator code, or its whole address. */
  totp?: string | undefined;
  notes?: string | undefined;
  /** Of a variable. */
  value?: string | undefined;
  fields?: readonly Extra[] | undefined;
  passkey?: Readonly<Record<string, unknown>> | undefined;
}

export type Has = 'password' | 'totp' | 'notes' | 'value' | 'passkey';
/** What is seen. */
export interface Seen {
  sort: Sort;
  title: string;
  section?: string;
  user?: string;
  addresses?: readonly string[];
  /** What a passkey is for. */
  site?: string;
  /** Without a value where it is hidden. */
  fields?: readonly { name: string; value?: string; hidden?: true }[];
  has: readonly Has[];
}
export interface Hidden {
  password?: string;
  totp?: string;
  notes?: string;
  value?: string;
  passkey?: Readonly<Record<string, unknown>>;
  /** By their place. */
  fields?: Readonly<Record<string, string>>;
}

const HAS: readonly Has[] = ['password', 'totp', 'notes', 'value', 'passkey'];

/** What stands for an entry that was encrypted with something else. */
export const UNOPENED: Entry = { sort: 'note', title: 'An entry that does not open' };

const isObject = (value: unknown): value is Readonly<Record<string, unknown>> => typeof value === 'object' && value !== null && !Array.isArray(value);
const texts = (value: unknown): string[] => (Array.isArray(value) ? value.filter((one) => typeof one === 'string') : []);
/** Only the texts of these names. */
const textsIn = (it: Readonly<Record<string, unknown>>, names: readonly string[]): Record<string, string> => Object.fromEntries(names.flatMap((name) => { const value = it[name]; return typeof value === 'string' ? [[name, value]] : []; }));

/** What was in an encrypted entry, as something a page can show. Nobody checked it
 * before: the server cannot, and whoever wrote it may have used any program. */
export function seenOf(value: unknown): Seen {
  const it = isObject(value) ? value : {};
  const [sort, addresses, has] = [SORTS.find((one) => one === it.sort) ?? 'note', texts(it.addresses), HAS.filter((one) => texts(it.has).includes(one))];
  const fields = Array.isArray(it.fields) ? it.fields.map((one: unknown) => { const field = isObject(one) ? one : {}; return { name: '', ...textsIn(field, ['name']), ...(field.hidden === true ? { hidden: true as const } : textsIn(field, ['value'])) }; }) : [];
  return { sort, title: UNOPENED.title, ...textsIn(it, ['title', 'section', 'user', 'site']), has, ...(addresses.length > 0 && { addresses }), ...(fields.length > 0 && { fields }) };
}
export function hiddenOf(value: unknown): Hidden {
  const it = isObject(value) ? value : {};
  const { passkey, fields } = it;
  return { ...textsIn(it, ['password', 'totp', 'notes', 'value']), ...(isObject(passkey) && { passkey }), ...(isObject(fields) && { fields: textsIn(fields, Object.keys(fields)) }) };
}

export function split(entry: Entry): { show: Seen; hide: Hidden } {
  const { sort, title, section, user, addresses, fields, passkey } = entry;
  const has = HAS.filter((name) => entry[name]);
  const site = passkey?.site;
  const hidden = Object.fromEntries((fields ?? []).flatMap((one, i) => (one.hidden ? [[String(i), one.value]] : [])));
  return {
    show: {
      sort, title, has, ...(section && { section }), ...(user && { user }), ...(addresses && addresses.length > 0 && { addresses }), ...(typeof site === 'string' && { site }),
      ...(fields && fields.length > 0 && { fields: fields.map((one) => (one.hidden ? { name: one.name, hidden: true as const } : { name: one.name, value: one.value })) }),
    },
    hide: { ...Object.fromEntries(has.map((name) => [name, entry[name]])), ...(fields && fields.length > 0 && { fields: hidden }) },
  };
}

export function join(show: Seen, hide: Hidden): Entry {
  const { sort, title, section, user, addresses, fields } = show;
  const { fields: hidden, ...rest } = hide;
  return { sort, title, section, user, addresses, ...rest, ...(fields && { fields: fields.map((one, i) => ({ name: one.name, value: (one.hidden ? hidden?.[i] : one.value) ?? '', hidden: one.hidden === true })) }) };
}

/** One hidden thing by its name, as the driver calls it. */
export function hiddenIn(hide: Hidden, field: string): string | undefined {
  if (field.startsWith('fields/')) return hide.fields?.[field.slice(7)];
  const value = (hide as Readonly<Record<string, unknown>>)[field];
  return typeof value === 'string' ? value : value === undefined ? undefined : JSON.stringify(value, null, 2);
}

/** An entry without what is empty, for the driver. */
export const sent = (entry: Entry): Record<string, unknown> => Object.fromEntries(Object.entries(entry).filter(([, value]) => value !== undefined && value !== '' && !(Array.isArray(value) && value.length === 0)));

/** What to call it in a list: where it is used, or who it is. */
export const about = (seen: Seen): string => seen.user ?? seen.site ?? (seen.addresses?.[0] ? hostOf(seen.addresses[0]) : '');

export function hostOf(address: string): string {
  try {
    return new URL(/^[a-z][\w+.-]*:/i.test(address) ? address : `https://${address}`).hostname.replace(/^www\./, '') || address;
  } catch {
    return address;
  }
}
/** An address that a press may open. Never one that runs something. */
export function linkOf(address: string): string | undefined {
  try {
    const url = new URL(/^[a-z][\w+.-]*:/i.test(address) ? address : `https://${address}`);
    return url.protocol === 'https:' || url.protocol === 'http:' ? url.href : undefined;
  } catch {
    return undefined;
  }
}

export const NAMES: Readonly<Record<Sort, { one: string; many: string }>> = {
  login: { one: 'Sign-in', many: 'Sign-ins' },
  passkey: { one: 'Passkey', many: 'Passkeys' },
  note: { one: 'Note', many: 'Notes' },
  variable: { one: 'Variable', many: 'Variables' },
};

/** Whether something fits what somebody types to find it. Only what is seen. */
export function fits(seen: Seen, words: string): boolean {
  const all = [seen.title, seen.section, seen.user, seen.site, ...(seen.addresses ?? []), ...(seen.fields ?? []).flatMap((one) => [one.name, one.value])].join(' ').toLowerCase();
  return words.toLowerCase().split(/\s+/).every((word) => all.includes(word));
}

/** Sections people made come first, by name, then the rest by what it is. */
export const sectionOf = (seen: Seen): string => seen.section || NAMES[seen.sort].many;
export function inOrder<I extends { seen: Seen }>(items: readonly I[]): I[] {
  const rank = ({ section, sort }: Seen) => (section ? 0 : 1 + SORTS.indexOf(sort));
  return items.toSorted((a, b) => rank(a.seen) - rank(b.seen) || sectionOf(a.seen).localeCompare(sectionOf(b.seen)) || a.seen.title.localeCompare(b.seen.title, undefined, { numeric: true }) || about(a.seen).localeCompare(about(b.seen)));
}

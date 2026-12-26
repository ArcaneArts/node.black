// A domain as its page shows it.

import type { NodeRecord } from '@node-black/client';

const text = (record: NodeRecord | undefined, field: string): string => { const value = record?.fields[field]; return typeof value === 'string' ? value : ''; };
const number = (record: NodeRecord | undefined, field: string): number | undefined => { const value = record?.fields[field]; return typeof value === 'number' ? value : undefined; };

/** One record, as somebody reads it. */
export interface Line {
  id: string;
  /** In front of the domain, or `@` for the domain itself. */
  name: string;
  type: string;
  value: string;
  priority: number | undefined;
  ttl: number | undefined;
  note: string;
  off: boolean;
}

export const lineOf = (record: NodeRecord): Line => ({
  id: record.id, name: text(record, 'name'), type: text(record, 'type'), value: text(record, 'value'),
  priority: number(record, 'priority'), ttl: number(record, 'ttl'), note: text(record, 'note'), off: record.fields.off === true,
});

/** The whole name: `www.example.org`. */
export const wholeName = (name: string, domain: string): string => (name === '@' || name === '' ? domain : `${name}.${domain}`);

/** The domain itself first, then by name. What a name leads to comes before what
 * only programs read. */
const TYPES = ['A', 'AAAA', 'CNAME', 'MX', 'NS'];
export function inOrder(lines: readonly Line[]): Line[] {
  const rank = (type: string) => { const at = TYPES.indexOf(type); return at < 0 ? TYPES.length : at; };
  return lines.toSorted((a, b) => Number(b.name === '@') - Number(a.name === '@') || a.name.localeCompare(b.name) || rank(a.type) - rank(b.type) || a.type.localeCompare(b.type) || (a.priority ?? 0) - (b.priority ?? 0) || a.value.localeCompare(b.value));
}

/** Whether a line fits what somebody types to find it. */
export const fits = (line: Line, words: string, domain: string): boolean => {
  const all = `${wholeName(line.name, domain)} ${line.type} ${line.value} ${line.note}`.toLowerCase();
  return words.toLowerCase().split(/\s+/).every((word) => all.includes(word));
};

/** The value with what stands before it in a zone file. */
export const shownValue = (line: Pick<Line, 'priority' | 'value'>): string => (line.priority === undefined ? line.value : `${line.priority} ${line.value}`);

/** How long others keep something: `5 min`, `1 h`. */
export function lasts(seconds: number): string {
  for (const [size, unit] of [[86_400, 'd'], [3600, 'h'], [60, 'min']] as const) if (seconds >= size && seconds % size === 0) return `${seconds / size} ${unit}`;
  return `${seconds} s`;
}

/** Something that is probably not meant. It forbids nothing. */
export interface Hint {
  on: string | null;
  id: string;
  why: string;
}

/** What the driver says about a domain, or about a record somebody is writing. */
export interface Hints {
  hints: Hint[];
  servers: Hint[];
  /** The record as it will be kept, or null. */
  would: { name?: string; value?: string; priority?: number } | null;
  /** Where this server answers questions about names, or null if it does not. */
  answers_at: string | null;
}

export interface NameServer {
  id: string;
  host: string;
  ipv4: string;
  ipv6: string;
}
export const serverOf = (record: NodeRecord): NameServer => ({ id: record.id, host: text(record, 'host'), ipv4: text(record, 'ipv4'), ipv6: text(record, 'ipv6') });
export const addressesOf = (server: NameServer): string[] => [server.ipv4, server.ipv6].filter(Boolean);
/** Whether a name is in the domain itself, so that nobody finds it without its
 * address at the registrar. */
export const isInside = (host: string, domain: string): boolean => host === domain || host.endsWith(`.${domain}`);

/** What the servers of the ending said when somebody last looked. */
export interface Seen {
  at: number;
  state: 'nothing' | 'others' | 'partly' | 'ours';
  servers: { host: string; state: 'fine' | 'missing' | 'other_address' | 'not_ours'; addresses: string[] }[];
}
export const seenOf = (domain: NodeRecord | undefined): Seen | undefined => domain?.fields.seen as Seen | undefined;

export const SAYS: Readonly<Record<Seen['state'], string>> = {
  nothing: 'The registrar has no name servers for it yet, so nobody finds it.',
  others: 'The world still asks other name servers.',
  partly: 'Some of it is right at the registrar, and some is not.',
  ours: 'The world asks this server.',
};
export const SAYS_SERVER: Readonly<Record<Seen['servers'][number]['state'], string>> = {
  fine: 'Right at the registrar',
  missing: 'Not at the registrar yet',
  other_address: 'Another address at the registrar',
  not_ours: 'At the registrar, and not one of these',
};

/** Whether only this computer can ask, or somebody outside as well. */
export const onlyHere = (at: string): boolean => /^(127\.|\[::1\]|localhost)/.test(at);

/** What is left to do until the world finds a domain here, the first in front. */
export type Step = 'address' | 'answer' | 'registrar';
export function stepsLeft({ servers, answersAt, seen, domain }: { servers: readonly NameServer[]; answersAt: string | null; seen: Seen | undefined; domain: string }): Step[] {
  const found = servers.length > 0 && servers.every((one) => !isInside(one.host, domain) || addressesOf(one).length > 0);
  return [...(found ? [] : ['address' as const]), ...(answersAt === null || onlyHere(answersAt) ? ['answer' as const] : []), ...(seen?.state === 'ours' ? [] : ['registrar' as const])];
}

/** What it costs, in words: `12.50 EUR a year`. */
export function costOf(domain: NodeRecord | undefined): string | undefined {
  const cost = number(domain, 'cost');
  if (cost === undefined) return undefined;
  const years = number(domain, 'years') ?? 1;
  return `${cost.toFixed(2)} ${text(domain, 'currency')}`.trim() + (years === 1 ? ' a year' : ` for ${years} years`);
}

/** A new key that both servers have to know, as other name servers write it. */
export function newKey(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return btoa(String.fromCharCode(...bytes));
}

/** What another name server needs to fetch a domain from here, for two that many
 * people use. */
export function forOthers({ domain, from, key, secret }: { domain: string; from: string; key: string; secret: string }): { name: string; text: string }[] {
  const [host = '', port = '53'] = from.startsWith('[') ? [from.slice(1, from.indexOf(']')), from.split(']:')[1]] : from.split(':');
  return [
    { name: 'BIND', text: `key "${key}" { algorithm hmac-sha256; secret "${secret}"; };\nzone "${domain}" { type secondary; file "${domain}.db"; primaries { ${host} port ${port} key "${key}"; }; };` },
    { name: 'NSD', text: `key:\n  name: "${key}"\n  algorithm: hmac-sha256\n  secret: "${secret}"\nzone:\n  name: "${domain}"\n  request-xfr: AXFR ${host}@${port} ${key}\n  allow-notify: ${host} NOKEY` },
  ];
}

export { number, text };

/** A record that others look for before they send mail here, or believe it. */
export interface Need {
  id: 'mx' | 'address' | 'spf' | 'dkim' | 'dmarc' | 'reports';
  name: string;
  type: string;
  /** Empty if only the person can know it. */
  value: string;
  state: 'there' | 'missing' | 'other';
  /** What is there in its place. */
  now: readonly string[];
  optional: boolean;
}

/** What the domain says about its mail. */
export interface MailReply {
  name: string;
  on: boolean;
  /** It is fetched from another server, so it cannot have addresses here. */
  elsewhere: boolean;
  host: string | null;
  sending: Readonly<Record<string, string | number>>;
  /** Whether a password for the other server is kept. */
  relay_password: boolean;
  needs: readonly Need[];
  listens_at: string | null;
  calls_itself: string | null;
}

export const NEEDS: Readonly<Record<Need['id'], { name: string; short: string; why: string }>> = {
  mx: { name: 'Where mail goes (MX)', short: 'the MX record', why: 'Mail comes to this server' },
  address: { name: 'Where the mail server is', short: 'the address', why: 'Its name leads to an address' },
  spf: { name: 'Who may send (SPF)', short: 'SPF', why: 'It says who sends mail for the domain' },
  dkim: { name: 'The signature (DKIM)', short: 'DKIM', why: 'Others can check that mail is from here' },
  dmarc: { name: 'What to do with the rest (DMARC)', short: 'DMARC', why: 'It says what becomes of mail that only claims to be from here' },
  reports: { name: 'Reports about encryption', short: 'the reports', why: 'Others say when they could not encrypt' },
};
export const SAYS_NEED = { missing: 'Missing', other: 'Something else is there' } as const;

/** One thing the world was asked about its mail. */
export interface MailSeen {
  id: 'mx' | 'address' | 'back' | 'spf' | 'dkim' | 'dmarc';
  state: 'fine' | 'missing' | 'other';
  sees: readonly string[];
}

export const SEES: Readonly<Record<MailSeen['id'], { name: string; missing: string }>> = {
  mx: { name: 'Mail comes here', missing: 'Nobody knows where mail for it goes' },
  address: { name: 'The mail server has an address', missing: 'Its name leads nowhere' },
  back: { name: 'The address leads back to its name', missing: 'It does not. Whoever gave you the address can set that (reverse DNS), and many servers insist on it' },
  spf: { name: 'Who may send (SPF)', missing: 'Not there yet' },
  dkim: { name: 'The signature (DKIM)', missing: 'Not there yet' },
  dmarc: { name: 'What to do with the rest (DMARC)', missing: 'Not there yet' },
};

/** The address that stands for everything nobody else has. */
export const isRest = (one: NodeRecord): boolean => text(one, 'address').startsWith('*@');

/** By name, and everything else at the end. */
export const restOf = (a: NodeRecord, b: NodeRecord): number => Number(isRest(a)) - Number(isRest(b)) || text(a, 'address').localeCompare(text(b, 'address'));

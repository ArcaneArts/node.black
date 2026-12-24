// Made-up accounts, and everything an AI did with them.

import { daysAgo, hoursAgo, minutesAgo, NOW } from '../../data/time.ts';
import type { Kind, Level } from '../../data/types.ts';

export const ADDRESS = 'https://tidewater.example/mcp';

/** One change an AI made today. */
export interface Change {
  at: number;
  name: string;
  /** The folder it is in. */
  on: string;
  did: string;
  /** Someone else changed the same thing afterwards, so undo leaves it. */
  since?: { who: string; at: number };
}

/** An AI app or a script that acts as this user. */
export interface Connection {
  id: string;
  name: string;
  kind: 'app' | 'key';
  /** The folders it was given. `root` is everything the user can reach. */
  reach: string[];
  level: Exclude<Level, 'admin'>;
  made: number;
  last: number;
  /** For an avatar, who connected it. */
  by?: string;
  /** What it is doing this moment, and in which folder. */
  now?: string;
  nowOn?: string;
  /** How often it opened something straight inside each folder, in 30 days. */
  opened: Record<string, number>;
  changes: Change[];
  cut?: true;
  /** The moment everything was undone back to. */
  undone?: number | undefined;
}

export interface Device {
  id: string;
  name: string;
  is: 'laptop' | 'phone' | 'desktop';
  last: number;
  keeps: number;
  here?: true;
  out?: true;
}

export interface Account {
  id: string;
  made: number;
  by?: string;
  connections: Connection[];
  devices: Device[];
  signIn: { what: string; note: string }[];
  /** Gigabytes, or null for no limit. */
  quota: number | null;
  /** Bytes that are not in any folder. */
  old: number;
  trash: number;
  off?: boolean;
  /** For an avatar, the moment everything it did was undone back to. */
  undone?: number | undefined;
  /** Folders it asked for and did not get. */
  asked?: { on: string; times: number };
}

const today = (hour: number, minute: number) => Date.UTC(2026, 11, 24, hour, minute);

const scan = (n: number, minute: number, to: string): Change => ({ at: today(9, minute), name: to, on: 'scans', did: `Renamed from scan ${n}.pdf` });

const LAPTOP: Connection = {
  id: 'laptop', name: 'Claude on my laptop', kind: 'app', reach: ['root'], level: 'write',
  made: daysAgo(51), last: minutesAgo(0), now: 'Reading scan 0219.pdf', nowOn: 'scans',
  opened: { scans: 212, taxes: 2, boathouse: 31, api: 14 },
  changes: [
    { at: today(8, 52), name: 'launch brief.md', on: 'api', did: 'Changed', since: { who: 'claude', at: minutesAgo(3) } },
    { at: today(8, 57), name: 'launch brief.md', on: 'api', did: 'Changed', since: { who: 'claude', at: minutesAgo(3) } },
    scan(188, 21, 'mooring receipt.pdf'), scan(189, 22, 'mooring receipt 2.pdf'), scan(191, 22, 'engine manual.pdf'),
    scan(192, 24, 'engine manual 2.pdf'), scan(195, 29, 'harbor map 1988.pdf'), scan(196, 31, 'boat papers.pdf'),
    scan(197, 31, 'boat papers 2.pdf'), scan(199, 32, 'paint invoice.pdf'),
    { at: today(9, 40), name: 'survey.pdf', on: 'boathouse', did: 'Added' },
    scan(204, 53, 'sail order.pdf'), scan(205, 54, 'sail order 2.pdf'), scan(206, 58, 'letter from Lee.pdf'),
    { ...scan(210, 0, 'crane permit.pdf'), at: today(10, 6) }, { ...scan(211, 0, 'crane permit 2.pdf'), at: today(10, 7) },
    { ...scan(212, 0, 'dock drawing.pdf'), at: today(10, 7) }, { ...scan(215, 0, 'dock drawing 2.pdf'), at: today(10, 21) },
    { ...scan(216, 0, 'winter storage.pdf'), at: today(10, 22) }, { ...scan(217, 0, 'winter storage 2.pdf'), at: today(10, 24) },
    { ...scan(218, 0, 'keys and who has them.pdf'), at: today(10, 36) },
  ],
};

const SAMS: Connection[] = [
  LAPTOP,
  { id: 'phone', name: 'Phone assistant', kind: 'app', reach: ['root'], level: 'read', made: daysAgo(120), last: daysAgo(84), opened: {}, changes: [] },
  {
    id: 'editor', name: 'Editor at work', kind: 'app', reach: ['api'], level: 'write', made: daysAgo(33), last: hoursAgo(2), opened: { code: 240, launch: 3 },
    changes: [
      { at: today(8, 3), name: 'slots.rs', on: 'code', did: 'Changed' },
      { at: today(8, 11), name: 'slots.rs', on: 'code', did: 'Changed' },
      { at: today(8, 14), name: 'main.rs', on: 'code', did: 'Changed', since: { who: 'lee', at: hoursAgo(2) } },
      { at: today(8, 37), name: 'weather.rs', on: 'code', did: 'Added' },
    ],
  },
  { id: 'tides', name: 'tide table script', kind: 'key', reach: ['launch'], level: 'read', made: daysAgo(12), last: hoursAgo(4), opened: { launch: 24 }, changes: [] },
];

const AVATARS: Connection[] = [
  { id: 'dana-desk', name: "Dana's desk", kind: 'app', by: 'dana', reach: ['root'], level: 'write', made: daysAgo(60), last: minutesAgo(0), now: 'Editing launch brief.md', opened: {}, changes: [] },
  { id: 'night', name: 'night shift', kind: 'key', by: 'lee', reach: ['root'], level: 'write', made: daysAgo(18), last: hoursAgo(3), opened: {}, changes: [] },
];

/** What the avatar did, through whichever of its connections. */
export const AS_CLAUDE: Pick<Connection, 'opened' | 'changes' | 'now' | 'nowOn'> = {
  now: 'Editing launch brief.md', nowOn: 'api',
  opened: { api: 58, code: 131, contracts: 2, launch: 12, 'u-claude': 9 },
  changes: [
    { at: today(7, 8), name: 'upload.rs', on: 'code', did: 'Changed', since: { who: 'lee', at: hoursAgo(2) } },
    { at: today(7, 19), name: 'upload.rs', on: 'code', did: 'Changed', since: { who: 'lee', at: hoursAgo(2) } },
    { at: today(7, 26), name: 'retry.rs', on: 'code', did: 'Added' },
    { at: today(7, 31), name: 'retry.rs', on: 'code', did: 'Changed' },
    { at: today(7, 40), name: 'Retry failed uploads', on: 'code', did: 'Opened a pull request' },
    { at: today(9, 2), name: 'Launch call.ics', on: 'launch', did: 'Moved to 14:30', since: { who: 'dana', at: minutesAgo(26) } },
    { at: today(9, 4), name: 'Try it on the water.ics', on: 'launch', did: 'Added a place' },
    { at: today(10, 19), name: 'launch brief.md', on: 'api', did: 'Changed' },
    { at: today(10, 23), name: 'launch brief.md', on: 'api', did: 'Changed' },
    { at: today(10, 24), name: 'launch brief.md', on: 'api', did: 'Changed' },
    { at: today(10, 31), name: 'launch brief.md', on: 'api', did: 'Changed' },
    { at: today(10, 37), name: 'launch brief.md', on: 'api', did: 'Changed' },
  ],
};

const GB = 1_000_000_000;

const ACCOUNTS: Account[] = [
  {
    id: 'sam', made: Date.UTC(2024, 2, 3), by: 'dana', connections: SAMS, quota: 50, old: 3.1 * GB, trash: 1.2 * GB,
    devices: [
      { id: 'mac', name: 'MacBook', is: 'laptop', last: NOW, keeps: 20.3 * GB, here: true },
      { id: 'phone', name: 'Phone', is: 'phone', last: minutesAgo(35), keeps: 1.1 * GB },
      { id: 'old', name: 'Old laptop', is: 'laptop', last: daysAgo(71), keeps: 14 * GB },
    ],
    signIn: [
      { what: 'Passkeys', note: 'On the MacBook and the phone' },
      { what: 'Recovery code', note: 'Made 3 Mar 2024, never used' },
    ],
  },
  {
    id: 'dana', made: Date.UTC(2024, 1, 11), connections: [], quota: null, old: 6 * GB, trash: 0,
    devices: [{ id: 'mac', name: "Dana's desk", is: 'desktop', last: NOW, keeps: 60 * GB, here: true }],
    signIn: [{ what: 'Passkey', note: "On Dana's desk" }],
  },
  {
    id: 'lee', made: Date.UTC(2024, 4, 20), by: 'dana', quota: 20, old: 0, trash: 0,
    connections: [{
      id: 'mail', name: 'Mail helper', kind: 'app', reach: ['support', 'u-lee'], level: 'write', made: daysAgo(64), last: minutesAgo(12),
      opened: { support: 88, 'u-lee': 40 },
      changes: [
        { at: today(8, 44), name: 'Is the harbor closed on Friday.eml', on: 'support', did: 'Labelled' },
        { at: today(10, 28), name: 'Cannot sign in.eml', on: 'support', did: 'Replied', since: { who: 'lee', at: minutesAgo(12) } },
      ],
    }],
    devices: [
      { id: 'phone', name: 'Phone', is: 'phone', last: minutesAgo(12), keeps: 0.8 * GB },
      { id: 'studio', name: 'Studio PC', is: 'desktop', last: daysAgo(2), keeps: 31 * GB },
    ],
    signIn: [{ what: 'Passkey', note: 'On the phone' }, { what: 'Password', note: 'Set 20 May 2024' }],
  },
  {
    id: 'claude', made: daysAgo(60), by: 'dana', connections: AVATARS, quota: 5, old: 0.03 * GB, trash: 0, devices: [], signIn: [],
    asked: { on: 'legal', times: 10 },
  },
];

export const LONG_NAME =
  'Samuel who looks after the boathouse, the crane, the two rowing boats, the winter storage and everything else nobody wanted to look after, and who was asked for a full name and took the question seriously';
const LONG_APP =
  'The assistant on the laptop in the boathouse office, the one by the window, not the one with the broken hinge, set up by Lee in November so that somebody would finally rename eleven hundred scanned pages';

/** The account as it is, or as one of the awkward cases. */
export function accountFor(id: string, pretend: string | null): Account {
  const real = ACCOUNTS.find((one) => one.id === id) ?? { id, made: NOW, connections: [], devices: [], signIn: [], quota: 50, old: 0, trash: 0 };
  const first = real.connections[0];
  const others = real.connections.slice(1);
  if (pretend === 'new') {
    return {
      id, made: NOW, by: 'dana', connections: [], quota: real.quota, old: 0, trash: 0,
      devices: real.devices.filter((one) => one.here).map((one) => ({ ...one, keeps: 0 })), signIn: real.signIn.slice(0, 1).map((one) => ({ ...one, what: 'Passkey', note: 'On the MacBook' })),
    };
  }
  if (!first) return real;
  if (pretend === 'cut') return { ...real, connections: [{ ...first, cut: true }, ...others] };
  if (pretend === 'undone') return { ...real, connections: [{ ...first, undone: first.changes[0]?.at ?? NOW }, ...others] };
  if (pretend === 'full') return { ...real, old: 27.4 * GB, trash: 7.2 * GB };
  if (pretend === 'long') return { ...real, connections: [{ ...first, name: LONG_APP }, ...others] };
  if (pretend === 'many') return { ...real, connections: [{ ...first, opened: { archive: 49_741, ...first.opened } }, ...others] };
  return real;
}

/** Without a connection, the page is as old as the last time it was seen. */
export const SEEN = today(10, 14);
export const asSeen = <T extends Pick<Connection, 'changes' | 'last'>>(one: T): T =>
  ({ ...one, changes: one.changes.filter(({ at }) => at <= SEEN), last: Math.min(one.last, SEEN) });

/** One line of the access log. */
export interface Opened {
  id: string;
  on: string;
  name: string;
  kind: Kind;
  did: string;
  at: number;
}

const NAMES: Record<string, string[]> = {
  scans: ['scan 0219.pdf', 'keys and who has them.pdf', 'winter storage.pdf', 'dock drawing.pdf', 'crane permit.pdf', 'letter from Lee.pdf', 'sail order.pdf', 'boat papers.pdf', 'paint invoice.pdf'],
  taxes: ['taxes 2025.pdf', 'letter from the tax office.pdf'],
  boathouse: ['survey.pdf', 'budget.md', 'roof plan.png'],
  api: ['launch brief.md', 'README.md', 'harbor at dusk.png'],
  code: ['upload.rs', 'main.rs', 'retry.rs', 'slots.rs', 'weather.rs', 'Cargo.toml'],
  contracts: ['lease 2026.pdf', 'insurance.pdf'],
  launch: ['Launch call.ics', 'Try it on the water.ics', 'We open.ics'],
  support: ['Cannot sign in.eml', 'Is the harbor closed on Friday.eml', 'Two bookings, one boat.eml'],
  'u-claude': ['notes.md', 'what Dana likes.md'],
};

const KINDS: Record<string, Kind> = { pdf: 'pdf', md: 'markdown', png: 'picture', jpg: 'picture', rs: 'text', toml: 'text', ics: 'event', eml: 'message' };
export const kindOf = (name: string): Kind => KINDS[name.slice(name.lastIndexOf('.') + 1)] ?? 'text';

/** Every time it opened something, newest first. The numbers on the map are
 * counts of these lines. */
export function openedBy({ opened, changes, last }: Pick<Connection, 'opened' | 'changes' | 'last'>, undone?: number): Opened[] {
  const out: Opened[] = [];
  for (const [on, times] of Object.entries(opened)) {
    const changed = changes.filter((one) => one.on === on);
    for (const [i, { name, did, at, since }] of changed.entries()) {
      out.push({ id: `${on}-c${i}`, on, name, kind: kindOf(name), did: undone !== undefined && at >= undone && !since ? 'Undone' : did, at });
    }
    const names = NAMES[on];
    for (let i = 0; i < times - changed.length; i++) {
      const name = names ? (names[i % names.length] ?? 'file') : `IMG_${String(50_000 - i).padStart(5, '0')}.jpg`;
      // Close together at first, then thinning out over 30 days.
      const back = on === 'taxes' ? 78 * 60_000 + i * 90_000 : ((i + 0.3) / times) ** (times > 1000 ? 1 : 1.7) * 29 * 86_400_000;
      out.push({ id: `${on}-${i}`, on, name, kind: kindOf(name), did: 'Opened', at: last - back });
    }
  }
  return out.sort((a, b) => b.at - a.at);
}

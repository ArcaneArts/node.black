// What acts as somebody in the made-up organization: an AI over MCP, keys and
// devices, and what each of those did.

import type { Answer, Connection, Level } from '../generated.ts';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export interface PlayedConnection {
  id: string;
  user: string;
  name: string;
  kind: Connection['kind'];
  by: string;
  /** The folders it may use, by ID. Null for everything. */
  only: string[] | null;
  level: Level;
  made: number;
  used: number | null;
  on: boolean;
  /** Taken off for good, and only kept for its name. */
  over?: boolean;
  until?: number | null;
  /** How often it opened something straight in each folder, in 30 days. */
  opened?: Record<string, number>;
  /** What it changed today: when, what that is called, and the folder. */
  changed?: readonly { at: number; name: string; in: string; since?: { who: string; at: number } }[];
}

/** What was opened, one line for each thing. */
export type OpenedAt = Answer<'opened_by'>['items'][number] & { in: string; through: string | null };

const SCANS = ['mooring receipt', 'engine manual', 'harbor map 1988', 'boat papers', 'paint invoice', 'sail order', 'letter from Lee', 'crane permit', 'dock drawing', 'winter storage', 'keys and who has them'];
const NAMES: Readonly<Record<string, readonly string[]>> = {
  code: ['upload.rs', 'retry.rs', 'slots.rs', 'main.rs', 'weather.rs'], api: ['launch brief.md', 'README.md', 'harbor at dusk.png'], launch: ['Launch call', 'Try it on the water', 'We open'],
  boathouse: ['survey.pdf', 'budget.md', 'roof plan.png'], taxes: ['taxes 2025.pdf', 'letter from the tax office.pdf'], contracts: ['lease 2026.pdf'],
};
/** Things in a folder, with the times it was opened spread over them. */
export function openedIn(one: PlayedConnection, now: number): { name: string; in: string; times: number; last: number }[] {
  return Object.entries(one.opened ?? {}).flatMap(([folder, times], f) => {
    const names = folder === 'scans' ? Array.from({ length: Math.min(times, 60) }, (_, i) => (i < SCANS.length ? `${SCANS[i]}.pdf` : `scan ${String(219 - i).padStart(4, '0')}.pdf`)) : (NAMES[folder] ?? ['notes.md']);
    const each = Math.floor(times / names.length);
    return names.flatMap((name, i) => {
      const many = each + (i < times % names.length ? 1 : 0);
      return many === 0 ? [] : [{ name, in: folder, times: many, last: Math.min(one.used ?? now, now) - (i * 7 + f) * 7 * MINUTE }];
    });
  });
}

export function accounts(now: number): PlayedConnection[] {
  const today = (hour: number, minute: number) => Math.floor(now / DAY) * DAY + hour * HOUR + minute * MINUTE;
  const scan = (hour: number, minute: number, name: string) => ({ at: today(hour, minute), name: `${name}.pdf`, in: 'scans' });
  const brief = { name: 'launch brief.md', in: 'api', since: { who: 'claude', at: now - 3 * MINUTE } };
  const upload = { name: 'upload.rs', in: 'code', since: { who: 'lee', at: now - 2 * HOUR } };
  return [
    {
      id: 'laptop', user: 'sam', name: 'Claude on my laptop', kind: 'mcp', by: 'sam', only: null, level: 'admin', made: now - 51 * DAY, used: now, on: true,
      opened: { scans: 212, taxes: 2, boathouse: 31, api: 14 },
      changed: [
        { at: today(8, 52), ...brief }, { at: today(8, 57), ...brief }, scan(9, 21, 'mooring receipt'), scan(9, 22, 'mooring receipt 2'), scan(9, 22, 'engine manual'), scan(9, 24, 'engine manual 2'), scan(9, 29, 'harbor map 1988'), scan(9, 31, 'boat papers'),
        scan(9, 31, 'boat papers 2'), scan(9, 32, 'paint invoice'), { at: today(9, 40), name: 'survey.pdf', in: 'boathouse' }, scan(9, 53, 'sail order'), scan(9, 54, 'sail order 2'), scan(9, 58, 'letter from Lee'), scan(10, 6, 'crane permit'),
        scan(10, 7, 'crane permit 2'), scan(10, 7, 'dock drawing'), scan(10, 21, 'dock drawing 2'), scan(10, 22, 'winter storage'), scan(10, 24, 'winter storage 2'), scan(10, 36, 'keys and who has them'),
      ],
    },
    { id: 'frame', user: 'sam', name: 'photo frame', kind: 'key', by: 'sam', only: null, level: 'read', made: now - 120 * DAY, used: now - 84 * DAY, on: true },
    {
      id: 'editor', user: 'sam', name: 'Editor at work', kind: 'key', by: 'sam', only: ['api'], level: 'write', made: now - 33 * DAY, used: now - 2 * HOUR, on: true, opened: { code: 240, launch: 3 },
      changed: [{ at: today(8, 3), name: 'slots.rs', in: 'code' }, { at: today(8, 11), name: 'slots.rs', in: 'code' }, { at: today(8, 14), name: 'main.rs', in: 'code', since: { who: 'lee', at: now - 2 * HOUR } }, { at: today(8, 37), name: 'weather.rs', in: 'code' }],
    },
    { id: 'tides', user: 'sam', name: 'tide table script', kind: 'key', by: 'sam', only: ['launch'], level: 'read', made: now - 12 * DAY, used: now - 4 * HOUR, on: true, opened: { launch: 24 } },
    { id: 'macbook', user: 'sam', name: 'MacBook', kind: 'device', by: 'sam', only: null, level: 'admin', made: now - 660 * DAY, used: now, on: true },
    { id: 'phone', user: 'sam', name: 'Phone', kind: 'device', by: 'sam', only: null, level: 'admin', made: now - 400 * DAY, used: now - 35 * MINUTE, on: true },
    { id: 'old-laptop', user: 'sam', name: 'Old laptop', kind: 'device', by: 'sam', only: null, level: 'admin', made: now - 800 * DAY, used: now - 71 * DAY, on: true },
    { id: 'mail-helper', user: 'lee', name: 'Mail helper', kind: 'mcp', by: 'lee', only: null, level: 'admin', made: now - 70 * DAY, used: now - 12 * MINUTE, on: true, opened: { support: 64 } },
    { id: 'lee-phone', user: 'lee', name: 'Phone', kind: 'device', by: 'lee', only: null, level: 'admin', made: now - 500 * DAY, used: now - 12 * MINUTE, on: true },
    { id: 'studio', user: 'lee', name: 'Studio PC', kind: 'device', by: 'lee', only: null, level: 'admin', made: now - 500 * DAY, used: now - 2 * DAY, on: true },
    {
      id: 'dana-desk', user: 'claude', name: "Dana's desk", kind: 'mcp', by: 'dana', only: null, level: 'admin', made: now - 60 * DAY, used: now, on: true, opened: { api: 58, code: 101, contracts: 2, launch: 12 },
      changed: [
        { at: today(9, 2), name: 'Launch call', in: 'launch', since: { who: 'dana', at: now - 26 * MINUTE } }, { at: today(9, 4), name: 'Try it on the water', in: 'launch' },
        ...[19, 23, 24, 31, 37].map((minute) => ({ at: today(10, minute), name: 'launch brief.md', in: 'api' })),
      ],
    },
    {
      id: 'night', user: 'claude', name: 'night shift', kind: 'key', by: 'lee', only: null, level: 'write', made: now - 18 * DAY, used: now - 3 * HOUR, on: true, opened: { code: 30, claude: 9 },
      changed: [{ at: today(7, 8), ...upload }, { at: today(7, 19), ...upload }, { at: today(7, 26), name: 'retry.rs', in: 'code' }, { at: today(7, 31), name: 'retry.rs', in: 'code' }, { at: today(7, 40), name: 'Retry failed uploads', in: 'code' }],
    },
  ];
}

// A made-up organization, small enough to know by heart and large enough to be
// awkward: 50,000 pictures, 342 versions of one page, names of 200 characters.

import type { FieldDef, Kind, Level, Share } from '../generated.ts';
import { accounts } from './accounts.ts';
import { art } from './art.ts';
import { handbook } from './handbook.ts';
import type { PlayedDriver, Seed, World } from './server.ts';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
/** The moment all of it is about, so pictures stay the same. */
export const THEN = Date.UTC(2026, 11, 24, 10, 40);

const share = (level: Level, more: Partial<Share> = {}): Share => ({ level, only_here: false, until: null, ...more });

export const LONG = 'Minutes of the spring meeting about moving the winter storage from the old boathouse to the new one, including the part where everybody agreed and then changed its mind twice, final copy, signed 2.pdf';
export const LONG_FOLDER = 'Everything Lee collected about the first boathouse, from the letters in the attic to the photographs nobody can date, kept in one place until somebody has a free winter to sort it out properly, or not';

const BRIEF = `# Launch brief

We open the boathouse booking service on 14 January. This page says what has to be true by then and who is looking after it.

## Who it is for

People who already rent a boat from us, about 140 of them. They book by phone today, and most of them would rather not.

## What has to work

- Book, move and cancel a slot from a phone
- See who has the boat right now
- Get a message when the weather closes the harbor

## What can wait

Payments. Dana still sends the invoices, and that is fine for one season.

## Open questions

1. Do we keep the phone line open on Saturdays?
2. Who answers mail in the first week?
`;
/** The brief, going back: each line takes one change out again. */
const BRIEFS = [
  [/\n## Open questions[\s\S]*$/, ''],
  ['# Launch brief', '# Boathouse booking'],
  [' on 14 January. This page says what has to be true by then and who is looking after it.', ' in January.'],
  [', about 140 of them. They', '. They'],
  ['## What can wait\n\nPayments. Dana still sends the invoices, and that is fine for one season.\n', ''],
  ['- See who has the boat right now\n- Get a message when the weather closes the harbor\n', '- See who has the boat right now\n- Pay by card\n'],
  [/## Who it is for[\s\S]*?(?=## What has)/, ''],
].reduce<string[]>((all, [now, before]) => [(all[0] ?? '').replace(now as string | RegExp, before as string), ...all], [BRIEF]);

/** What is in the repository, below the name of its branch. */
const CODE: Record<string, string> = {
  'main/README.md': '# code\n\nBooks boats. `cargo run` starts it.\n',
  'main/src/main.rs': 'fn main() {\n    let boats = harbor::boats();\n    println!("{} boats are free", boats.len());\n}\n',
  'main/src/harbor/mod.rs': 'pub fn boats() -> Vec<Boat> {\n    Vec::new()\n}\n',
  'main/docs/tide table, 2027 & later.md': '# Tides\n\nLow at six.\n',
};

const README = `# api

The booking service. It runs on the server in the boathouse and nowhere else.

## Start it

\`\`\`
nbk sync /projects/api/code --always
cd ~/Tidewater/projects/api/code
cargo run
\`\`\`
`;
const BUDGET = '# Budget\n\nThe roof comes first. Everything else waits until we know what the roof costs.\n';

const field = (id: string, name: string, holds: FieldDef['holds'], required = false): FieldDef => ({ id, name, holds, required, indexed: false, worked_out: false });
/** What a search finds in a PDF of four pages. */
const LEASE = ['\fPage 1', 'Lease of the boathouse and the north pier', 'Between the harbor office and Tidewater, for the year 2026.', '\fPage 2', 'The rent is due on the first of each month. It covers water and the crane, and does not cover power.', '\fPage 3', 'Tidewater may put up signs, moor up to eleven boats, and use the slipway between sunrise and sunset.', '\fPage 4', 'Either side can end the lease with three months of notice. The harbor master settles what is not written here.'].join('\n');
const kind = (id: string, name: string, more: Partial<Kind> = {}): Kind => ({ id, name, backing: 'owned', sync: 'file', extensions: [], input: [], records: [], actions: [], activity: [], runners: [], provides: [], notices: [], live: [], defined_by: null, holds_nodes: false, settings: [], tucked: false, copy_last: [], ...more });

/** The kinds in the organization, and what one of them can do. Bring your own
 * for the driver you are building screens for. */
export const DRIVERS: readonly PlayedDriver[] = [
  { manifest: { id: 'files', version: '0', contract: 0, kinds: [kind('folder', 'Folder', { sync: 'own' }), kind('file', 'File')] } },
  { manifest: { id: 'users', version: '0', contract: 0, kinds: [kind('user', 'Avatar', { sync: 'records' })] } },
  { manifest: { id: 'repositories', version: '0', contract: 0, kinds: [kind('repository', 'Repository', { sync: 'own' })] } },
  { manifest: { id: 'mail', version: '0', contract: 0, kinds: [kind('inbox', 'Inbox', { sync: 'records' })] } },
  {
    manifest: {
      id: 'calendar', version: '0', contract: 0,
      kinds: [kind('calendar', 'Calendar', {
        sync: 'records', extensions: ['ics'],
        records: [{ id: 'event', personal: false, fields: [field('title', 'Title', 'text', true), field('start', 'Starts', 'time', true), field('end', 'Ends', 'time')] }] as Kind['records'],
        actions: [
          { id: 'add', name: 'Add an event', needs: 'write', on: null, below: false, can_wait: true, anyone: false, adds: null, undo: 'automatic', input: [field('title', 'Title', 'text', true), field('start', 'Starts', 'time', true)] },
          { id: 'move', name: 'Move', needs: 'write', on: 'event', below: false, can_wait: true, anyone: false, adds: null, undo: 'automatic', input: [field('start', 'Starts', 'time', true)] },
          { id: 'remove', name: 'Remove', needs: 'write', on: 'event', below: false, can_wait: true, anyone: false, adds: null, undo: 'automatic', input: [] },
        ],
        provides: [{ shape: 'events', record: 'event', fields: { title: 'title', start: 'start', end: 'end' } }],
      })],
    },
    act: ({ action, on, input }, { newId }) => {
      if (action === 'add') return { changes: [{ put: { kind: 'event', id: newId(), fields: input } }], said: 'added {title}', values: input };
      if (!on) return {};
      if (action === 'remove') return { changes: [{ remove: { kind: 'event', id: on.id } }], said: 'removed {title}', values: on.fields };
      const length = Number(on.fields.end) - Number(on.fields.start) || HOUR;
      const start = Number(input.start);
      return { changes: [{ patch: { kind: 'event', id: on.id, fields: { start, end: start + length } } }], said: 'moved {title}', values: on.fields };
    },
  },
];

export const ARCHIVE = 50_000;

/** Everything in the organization, as if it was `now`. */
export function tidewater(now: number = THEN): World {
  const ago = (n: number, unit: number) => now - n * unit;
  /** So not everything was saved at the same minute. */
  const on = (days: number, minutes: number) => ago(days, DAY) + minutes * MINUTE;
  const folder = (id: string, name: string, parent: string, by: string, at: number, more: Partial<Seed> = {}): Seed => ({ id, name, kind: 'folder', parent, by, at, ...more });
  const file = (id: string, name: string, parent: string, by: string, at: number, bytes: number, more: Partial<Seed> = {}): Seed => ({ id, name, kind: 'file', parent, by, at, bytes, ...more });
  const user = (id: string, called: string, bytes: number, by: string, at: number, more: Partial<Seed> = {}): Seed => ({ id, name: id, called, kind: 'user', parent: 'users', bytes, by, at, ...more });
  const event = (id: string, title: string, start: number, length: number) => ({ kind: 'event', id, fields: { title, start, end: start + length } });
  const briefs: [string, number, string][] = [
    ['dana', on(22, 95), 'wrote the first list'], ['sam', on(17, 312), 'added "Who it is for"'], ['lee', on(12, -84), 'swapped cards for weather messages'], ['dana', on(9, 221), 'added "What can wait"'],
    ['claude', on(6, 47), 'counted the people'], ['dana', on(3, 269), 'set the date'], ['dana', ago(20, HOUR), 'changed the title'], ['claude', ago(3, MINUTE), 'added "Open questions"'],
  ];
  return {
    drivers: DRIVERS,
    nodes: [
      { id: 'top', name: 'Tidewater', kind: 'folder', parent: null, by: 'dana', at: ago(3, MINUTE), shares: { dana: share('admin'), sam: share('write'), lee: share('read') } },
      folder('users', 'avatars', 'top', 'dana', ago(9, DAY)),
      user('sam', 'Sam', 4_300_000_000, 'sam', ago(1, HOUR), { made: Date.UTC(2024, 2, 3), quota: 50_000_000_000 }),
      folder('journal', 'journal', 'sam', 'sam', ago(1, DAY)),
      file('december', 'december.md', 'journal', 'sam', ago(1, DAY), 9_000, { text: '# December\n\nCold enough that the ropes are stiff. Nobody went out.\n' }),
      folder('scans', 'scans', 'sam', 'sam', ago(1, HOUR)),
      file('papers', 'boat papers.pdf', 'scans', 'sam', ago(1, HOUR), 4_000_000),
      file('scan', 'everything in the blue box.pdf', 'scans', 'sam', ago(30, DAY), 13_766_000_000),
      folder('taxes', 'taxes', 'sam', 'sam', ago(40, DAY)),
      file('taxes-2025', 'taxes 2025.pdf', 'taxes', 'sam', ago(40, DAY), 311_000_000),
      file('tax-letter', 'letter from the tax office.pdf', 'taxes', 'sam', ago(44, DAY), 1_000_000),
      user('dana', 'Dana', 41_200_000_000, 'dana', ago(4, MINUTE), { made: Date.UTC(2023, 8, 11) }),
      user('lee', 'Lee', 9_700_000_000, 'lee', ago(12, MINUTE), { made: Date.UTC(2024, 4, 20), quota: 20_000_000_000 }),
      user('claude', 'Claude', 212_000_000, 'dana', ago(3, DAY), { made: ago(60, DAY), free: true, quota: 5_000_000_000, shares: { dana: share('admin'), lee: share('admin') } }),

      folder('projects', 'projects', 'top', 'claude', ago(3, MINUTE), { shares: { sam: share('admin') } }),
      folder('api', 'api', 'projects', 'claude', ago(3, MINUTE), { shares: { lee: share('write'), claude: share('write', { until: now + 7 * DAY }) } }),
      { id: 'code', name: 'code', kind: 'repository', parent: 'api', by: 'lee', at: ago(2, HOUR), bytes: 184_000_000, status: { health: { stuck: { why: '1 of 2 pull requests is failing', fix: null } }, stats: [{ id: 'open', name: 'open pull requests', count: 2 }] }, lists: CODE },
      {
        id: 'launch', name: 'launch', kind: 'calendar', parent: 'api', by: 'dana', at: ago(26, MINUTE), bytes: 98_800,
        records: [event('ev1', 'Launch call', Date.UTC(2026, 11, 24, 15), 30 * MINUTE), event('ev2', 'Try it on the water', Date.UTC(2026, 11, 28, 9), 3 * HOUR), event('ev3', 'We open', Date.UTC(2027, 0, 14), DAY)],
      },
      file('brief', 'launch brief.md', 'api', 'claude', ago(3, MINUTE), 3_900, { text: BRIEF, versions: briefs.map(([by, at, said], i) => ({ by, at, said, text: BRIEFS[i] ?? BRIEF, bytes: 3_900 })) }),
      file('hero', 'harbor at dusk.png', 'api', 'dana', ago(5, HOUR), 8_400_000, {
        picture: art(7),
        versions: [
          { by: 'lee', at: on(26, 385), said: 'added it', picture: art(34, { crooked: true, dull: true }), bytes: 9_100_000 },
          { by: 'lee', at: on(26, 394), said: 'straightened the horizon', picture: art(34, { dull: true }), bytes: 9_000_000 },
          { by: 'claude', at: on(21, 40), said: 'took out the dust', picture: art(34, { dull: true }), bytes: 8_900_000 },
          { by: 'dana', at: on(12, 368), said: 'made it warmer', picture: art(34), bytes: 8_700_000 },
          { by: 'dana', at: ago(5, HOUR), said: 'replaced the picture', picture: art(7), bytes: 8_400_000 },
        ],
      }),
      file('readme', 'README.md', 'api', 'sam', ago(4, DAY), 1_200, { text: README }),
      folder('contracts', 'contracts', 'api', 'dana', ago(20, DAY), { limited: true, shares: { claude: share('read', { only_here: true }) } }),
      file('lease', 'lease 2026.pdf', 'contracts', 'dana', ago(20, DAY), 2_300_000, { scraped: LEASE, versions: [{ by: 'dana', at: ago(33, DAY), said: 'added it' }, { by: 'dana', at: ago(20, DAY), said: 'replaced it with the signed copy' }] }),
      file('insurance', 'insurance.pdf', 'contracts', 'dana', ago(31, DAY), 910_000),
      folder('interviews', 'interviews', 'api', 'sam', ago(4, HOUR)),

      folder('boathouse', 'boathouse', 'projects', 'sam', ago(1, HOUR)),
      file('survey', 'survey.pdf', 'boathouse', 'sam', ago(1, HOUR), 48_000_000),
      file('roof', 'roof plan.png', 'boathouse', 'lee', ago(8, DAY), 5_100_000, { picture: art(21) }),
      file('budget', 'budget.md', 'boathouse', 'dana', ago(2, DAY), 2_200, { text: BUDGET, status: { health: { stuck: { why: 'Two versions, pick one', fix: 'Open it and choose' } }, stats: [] } }),
      file('minutes', LONG, 'boathouse', 'lee', ago(240, DAY), 320_000),
      folder('attic', LONG_FOLDER, 'boathouse', 'lee', ago(90, DAY)),
      file('letters', 'letters.pdf', 'attic', 'lee', ago(90, DAY), 7_100_000),

      folder('photos', 'photos', 'top', 'lee', ago(140, DAY), { shares: { lee: share('write') } }),
      folder('archive', 'archive', 'photos', 'sam', ago(300, DAY), { bytes: 214_000_000_000 }),
      folder('summer', 'summer 2026', 'photos', 'lee', ago(140, DAY)),
      ...['first morning', 'low tide', 'the regatta', 'fog', 'last swim'].map((name, i) => file(`summer-${i}`, `${name}.jpg`, 'summer', 'lee', ago(140 + i * 6, DAY), 3_200_000 + i * 710_000, { picture: art(31 + i * 5) })),

      { id: 'support', name: 'support', kind: 'inbox', parent: 'top', by: 'lee', at: ago(12, MINUTE), bytes: 3_800_000_000, shares: { lee: share('write') }, status: { health: 'fine', stats: [{ id: 'unread', name: 'unread', count: 4 }] } },
      folder('legal', 'legal', 'top', 'dana', ago(18, DAY), { limited: true }),
      file('handbook', 'handbook.md', 'top', 'dana', ago(5, DAY), 14_200, { versions: handbook(now).map((one) => ({ ...one, bytes: 14_200 })) }),
      file('crest', 'old harbor.png', 'top', 'lee', ago(60, DAY), 640_000, { picture: art(12) }),
    ],
    // The pictures share a few drawings, since nobody looks at all of them.
    inside: (id) => (id === 'archive' ? Array.from({ length: ARCHIVE }, (_, i) => file(`archive-${i}`, `IMG_${String(i + 1).padStart(5, '0')}.jpg`, 'archive', i % 7 === 0 ? 'lee' : 'sam', ago(2800 - i / 20, DAY), 2_400_000 + ((i * 7919) % 3_900_000), { picture: SHARED[i % SHARED.length] })) : undefined),
    happened: [
      { on: 'brief', who: 'sam', at: ago(48, MINUTE), said: 'commented on "Who it is for"' },
      { on: 'launch', who: 'dana', at: ago(26, MINUTE), said: 'moved Launch call to 15:00' },
      { on: 'code', who: 'lee', at: ago(2, HOUR), said: 'pushed 2 commits to retry-uploads' },
      { on: 'code', who: 'claude', at: ago(3, HOUR), said: 'opened "Retry failed uploads"' },
      { on: 'code', who: 'dana', at: ago(1, DAY), said: 'merged "Smaller images"' },
      { on: 'support', who: 'lee', at: ago(12, MINUTE), said: 'replied to "Cannot sign in"' },
      { on: 'survey', who: 'sam', at: ago(1, HOUR), said: 'added survey.pdf' },
      { on: 'summer', who: 'lee', at: ago(140, DAY), said: 'added 5 pictures' },
      { on: 'archive', who: 'sam', at: ago(300, DAY), said: 'moved 50,000 pictures here' },
    ],
    threads: [
      { on: 'hero', id: 'boats', place: { x: 0.628, y: 0.6 }, rev: 5, remarks: [{ who: 'lee', at: ago(4, HOUR), text: 'Can we lose these two? They are not our boats.' }, { who: 'dana', at: ago(3, HOUR), text: 'They were there. I would leave them.' }] },
      { on: 'hero', id: 'sky', place: { x: 0.8, y: 0.2 }, rev: 5, remarks: [{ who: 'sam', at: ago(2, HOUR), text: 'The headline goes here, so please keep this corner empty.' }] },
      { on: 'hero', id: 'mast', place: { x: 0.358, y: 0.5 }, rev: 4, remarks: [{ who: 'claude', at: on(11, -70), text: 'On a phone the headline runs into this mast.' }] },
      { on: 'brief', id: 'count', place: { quote: 'about 140 of them' }, rev: 8, remarks: [{ who: 'sam', at: ago(48, MINUTE), text: 'Is that people or boats? I count 128 people.' }, { who: 'claude', at: ago(41, MINUTE), text: 'Boats. 12 people rent two.' }] },
      { on: 'brief', id: 'phone', place: { quote: 'Do we keep the phone line open on Saturdays?' }, rev: 8, remarks: [{ who: 'dana', at: ago(2, MINUTE), text: 'Yes, until March.' }] },
      { on: 'handbook', id: 'log', place: { quote: 'before leaving, not after' }, rev: 342, remarks: [{ who: 'dana', at: on(4, 25), text: 'Three people forgot this week. One of them was me.' }, { who: 'sam', at: on(4, 100), text: 'There is a pen on a string now.' }] },
      { on: 'lease', id: 'signed', rev: 2, remarks: [{ who: 'dana', at: ago(20, DAY), text: 'This is the signed one. The draft is one version back.' }] },
    ],
    connections: accounts(now),
    notices: [
      { to: 'sam', what: 'mentioned', on: 'brief', who: 'dana', at: ago(2, MINUTE), said: 'mentioned you in launch brief.md: "Can you ask Lee about the phone line?"' },
      { to: 'sam', what: 'asked', on: 'boathouse', who: 'claude', at: ago(25, MINUTE), said: 'wants access to boathouse', times: 10 },
      { to: 'sam', what: 'stuck', on: 'code', at: ago(2, HOUR), said: '1 of 2 pull requests is failing' },
      { to: 'sam', what: 'commented', on: 'hero', who: 'lee', at: ago(4, HOUR), said: 'commented on harbor at dusk.png', times: 2, seen: true },
      { to: 'sam', what: 'filling', at: ago(30, HOUR), said: 'Your folder is 90% full', seen: true },
      { to: 'sam', what: 'shared', on: 'support', who: 'lee', at: ago(6, DAY), said: 'shared support with you', seen: true },
    ],
    here: [{ on: 'brief', who: 'claude', place: { typing: true } }, { on: 'api', who: 'dana' }],
  };
}
const SHARED = Array.from({ length: 48 }, (_, i) => art(i));

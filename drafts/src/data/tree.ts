import { daysAgo, hoursAgo, minutesAgo } from './time.ts';
import type { Item } from './types.ts';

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

const README = `# api

The booking service. It runs on the server in the boathouse and nowhere else.

## Start it

\`\`\`
nbk sync /projects/api/code --always
cd ~/Tidewater/projects/api/code
cargo run
\`\`\`
`;

/** 200 characters each, to see what they do to a screen. */
export const LONG =
  'Minutes of the spring meeting about moving the winter storage from the old boathouse to the new one, including the part where everybody agreed and then changed its mind twice, final copy, signed 2.pdf';

export const LONG_FOLDER =
  'Everything Lee collected about the first boathouse, from the letters in the attic to the photographs nobody can date, kept in one place until somebody has a free winter to sort it out properly, or not';

/** Everything in the organization except the big archive, which is made when
 * someone opens it. */
export const ITEMS: Item[] = [
  { id: 'root', name: 'Tidewater', kind: 'folder', parent: null, bytes: 0, by: 'dana', at: minutesAgo(3), sync: 'here' },

  { id: 'users', name: 'users', kind: 'folder', parent: 'root', bytes: 0, by: 'dana', at: daysAgo(9), sync: 'here' },
  { id: 'u-sam', name: 'sam', kind: 'person', parent: 'users', bytes: 4_300_000_000, by: 'sam', at: hoursAgo(1), sync: 'always', live: { tone: 'quiet', text: 'You' } },
  { id: 'journal', name: 'journal', kind: 'folder', parent: 'u-sam', bytes: 13_991_000, by: 'sam', at: daysAgo(1), sync: 'always' },
  { id: 'december', name: 'december.md', kind: 'markdown', parent: 'journal', bytes: 9_000, by: 'sam', at: daysAgo(1), sync: 'always', body: '# December\n\nCold enough that the ropes are stiff. Nobody went out.\n' },
  { id: 'scans', name: 'scans', kind: 'folder', parent: 'u-sam', bytes: 13_770_000_000, by: 'sam', at: hoursAgo(1), sync: 'always' },
  { id: 'papers', name: 'boat papers.pdf', kind: 'pdf', parent: 'scans', bytes: 4_000_000, by: 'sam', at: hoursAgo(1), sync: 'always' },
  { id: 'taxes', name: 'taxes', kind: 'folder', parent: 'u-sam', bytes: 0, by: 'sam', at: daysAgo(40), sync: 'always' },
  { id: 'taxes-2025', name: 'taxes 2025.pdf', kind: 'pdf', parent: 'taxes', bytes: 311_000_000, by: 'sam', at: daysAgo(40), sync: 'always' },
  { id: 'tax-letter', name: 'letter from the tax office.pdf', kind: 'pdf', parent: 'taxes', bytes: 1_000_000, by: 'sam', at: daysAgo(44), sync: 'always' },
  { id: 'u-dana', name: 'dana', kind: 'person', parent: 'users', bytes: 41_200_000_000, by: 'dana', at: minutesAgo(4), sync: 'online', live: { tone: 'quiet', text: 'In projects/api', person: true } },
  { id: 'u-lee', name: 'lee', kind: 'person', parent: 'users', bytes: 9_700_000_000, by: 'lee', at: minutesAgo(12), sync: 'online' },
  { id: 'u-claude', name: 'claude', kind: 'avatar', parent: 'users', bytes: 212_000_000, by: 'dana', at: daysAgo(3), sync: 'online', live: { tone: 'quiet', text: 'Editing launch brief.md', person: true } },

  { id: 'projects', name: 'projects', kind: 'folder', parent: 'root', bytes: 0, by: 'claude', at: minutesAgo(3), sync: 'here' },
  { id: 'api', name: 'api', kind: 'folder', parent: 'projects', bytes: 0, by: 'claude', at: minutesAgo(3), sync: 'always' },
  {
    id: 'code', name: 'code', kind: 'repository', parent: 'api', bytes: 184_000_000, by: 'lee', at: hoursAgo(2), sync: 'always',
    live: { tone: 'trouble', text: '1 of 2 pull requests is failing' },
    inside: [
      { title: 'Retry failed uploads', note: 'Claude, tests failing', tone: 'trouble' },
      { title: 'Show who has the boat', note: 'Lee, ready to merge' },
      { title: '3 changed files on the laptop', note: 'You, not pushed yet', tone: 'attention' },
    ],
  },
  { id: 'src', name: 'src', kind: 'folder', parent: 'code', bytes: 0, by: 'lee', at: hoursAgo(2), sync: 'always' },
  { id: 'main-rs', name: 'main.rs', kind: 'text', parent: 'src', bytes: 4_120, by: 'lee', at: hoursAgo(2), sync: 'always', body: 'fn main() {\n    boathouse::serve();\n}\n' },
  { id: 'upload-rs', name: 'upload.rs', kind: 'text', parent: 'src', bytes: 11_800, by: 'claude', at: hoursAgo(3), sync: 'always', body: 'pub async fn upload(file: File) -> Result<Blob> {\n    retry(3, || send(&file)).await\n}\n' },
  { id: 'cargo', name: 'Cargo.toml', kind: 'text', parent: 'code', bytes: 640, by: 'dana', at: daysAgo(6), sync: 'always', body: '[package]\nname = "boathouse"\n' },
  {
    id: 'launch', name: 'launch', kind: 'calendar', parent: 'api', bytes: 96_000, by: 'dana', at: minutesAgo(26), sync: 'always',
    live: { tone: 'quiet', text: 'Launch call today at 15:00' },
    inside: [
      { title: 'Launch call', note: 'Today, 15:00 to 15:30' },
      { title: 'Try it on the water', note: 'Mon 28 Dec, 9:00' },
      { title: 'We open', note: 'Thu 14 Jan, all day' },
    ],
  },
  { id: 'ev1', name: 'Launch call.ics', kind: 'event', parent: 'launch', bytes: 1_100, by: 'dana', at: minutesAgo(26), sync: 'always' },
  { id: 'ev2', name: 'Try it on the water.ics', kind: 'event', parent: 'launch', bytes: 900, by: 'sam', at: daysAgo(2), sync: 'always' },
  { id: 'ev3', name: 'We open.ics', kind: 'event', parent: 'launch', bytes: 800, by: 'dana', at: daysAgo(12), sync: 'always' },
  { id: 'brief', name: 'launch brief.md', kind: 'markdown', parent: 'api', bytes: 3_900, by: 'claude', at: minutesAgo(3), sync: 'always', body: BRIEF, live: { tone: 'quiet', text: 'Claude is editing', person: true } },
  { id: 'hero', name: 'harbor at dusk.png', kind: 'picture', parent: 'api', bytes: 8_400_000, by: 'dana', at: hoursAgo(5), sync: 'always', seed: 7 },
  { id: 'readme', name: 'README.md', kind: 'markdown', parent: 'api', bytes: 1_200, by: 'sam', at: daysAgo(4), sync: 'always', body: README },
  { id: 'contracts', name: 'contracts', kind: 'folder', parent: 'api', bytes: 0, by: 'dana', at: daysAgo(20), sync: 'here' },
  { id: 'lease', name: 'lease 2026.pdf', kind: 'pdf', parent: 'contracts', bytes: 2_300_000, by: 'dana', at: daysAgo(20), sync: 'here' },
  { id: 'insurance', name: 'insurance.pdf', kind: 'pdf', parent: 'contracts', bytes: 910_000, by: 'dana', at: daysAgo(31), sync: 'online' },
  { id: 'interviews', name: 'interviews', kind: 'folder', parent: 'api', bytes: 0, by: 'sam', at: hoursAgo(4), sync: 'online' },

  { id: 'boathouse', name: 'boathouse', kind: 'folder', parent: 'projects', bytes: 0, by: 'sam', at: hoursAgo(1), sync: 'here' },
  { id: 'survey', name: 'survey.pdf', kind: 'pdf', parent: 'boathouse', bytes: 48_000_000, by: 'sam', at: hoursAgo(1), sync: 'here', live: { tone: 'moving', text: 'Sending, 31 of 48 MB', progress: 0.64 } },
  { id: 'roof', name: 'roof plan.png', kind: 'picture', parent: 'boathouse', bytes: 5_100_000, by: 'lee', at: daysAgo(8), sync: 'online', seed: 21 },
  { id: 'budget', name: 'budget.md', kind: 'markdown', parent: 'boathouse', bytes: 2_200, by: 'dana', at: daysAgo(2), sync: 'here', body: '# Budget\n\nThe roof comes first. Everything else waits until we know what the roof costs.\n', live: { tone: 'attention', text: 'Two versions, pick one' } },
  { id: 'minutes', name: LONG, kind: 'pdf', parent: 'boathouse', bytes: 320_000, by: 'lee', at: daysAgo(240), sync: 'online' },

  { id: 'attic', name: LONG_FOLDER, kind: 'folder', parent: 'boathouse', bytes: 0, by: 'lee', at: daysAgo(90), sync: 'here' },
  { id: 'letters', name: 'letters.pdf', kind: 'pdf', parent: 'attic', bytes: 7_100_000, by: 'lee', at: daysAgo(90), sync: 'here' },

  { id: 'photos', name: 'photos', kind: 'folder', parent: 'root', bytes: 0, by: 'lee', at: daysAgo(140), sync: 'here' },
  { id: 'archive', name: 'archive', kind: 'folder', parent: 'photos', bytes: 214_000_000_000, by: 'sam', at: daysAgo(300), sync: 'online' },
  { id: 'summer', name: 'summer 2026', kind: 'folder', parent: 'photos', bytes: 0, by: 'lee', at: daysAgo(140), sync: 'here' },
  ...['first morning', 'low tide', 'the regatta', 'fog', 'last swim'].map(
    (name, i): Item => ({
      id: `summer-${i}`, name: `${name}.jpg`, kind: 'picture', parent: 'summer', bytes: 3_200_000 + i * 710_000,
      by: 'lee', at: daysAgo(140 + i * 6), sync: i < 3 ? 'here' : 'online', seed: 31 + i * 5,
    }),
  ),

  {
    id: 'support', name: 'support', kind: 'inbox', parent: 'root', bytes: 3_800_000_000, by: 'lee', at: minutesAgo(12), sync: 'here',
    live: { tone: 'quiet', text: '4 unread' },
    inside: [
      { title: 'Cannot sign in', note: 'Lee replied 12 min ago' },
      { title: 'Is the harbor closed on Friday?', note: 'Unread' },
      { title: 'Two bookings, one boat', note: 'Unread' },
    ],
  },
  { id: 'm1', name: 'Cannot sign in.eml', kind: 'message', parent: 'support', bytes: 8_100, by: 'lee', at: minutesAgo(12), sync: 'here' },
  { id: 'm2', name: 'Is the harbor closed on Friday.eml', kind: 'message', parent: 'support', bytes: 5_300, by: 'lee', at: hoursAgo(3), sync: 'here' },
  { id: 'm3', name: 'Two bookings, one boat.eml', kind: 'message', parent: 'support', bytes: 6_900, by: 'lee', at: hoursAgo(5), sync: 'here' },

  { id: 'legal', name: 'legal', kind: 'folder', parent: 'root', bytes: 0, by: 'dana', at: daysAgo(18), sync: 'online', closed: true },
  { id: 'handbook', name: 'handbook.md', kind: 'markdown', parent: 'root', bytes: 14_200, by: 'dana', at: daysAgo(5), sync: 'here', body: '# Handbook\n\nHow we do things. If something here is wrong, fix it. You do not need to ask.\n\n## Boats\n\nWhoever takes the boat out writes it down before leaving, not after.\n' },
  { id: 'crest', name: 'old harbor.png', kind: 'picture', parent: 'root', bytes: 640_000, by: 'lee', at: daysAgo(60), sync: 'here', seed: 12 },
];

export const ARCHIVE_SIZE = 50_000;

/** The 50,000 files in photos/archive. */
export function makeArchive(): Item[] {
  return Array.from({ length: ARCHIVE_SIZE }, (_, i): Item => ({
    id: `archive-${i}`,
    name: `IMG_${String(i + 1).padStart(5, '0')}.jpg`,
    kind: 'picture',
    parent: 'archive',
    bytes: 2_400_000 + ((i * 7919) % 3_900_000),
    by: i % 7 === 0 ? 'lee' : 'sam',
    at: daysAgo(2800 - i / 20),
    sync: i % 41 === 0 ? 'here' : 'online',
    seed: i,
  }));
}

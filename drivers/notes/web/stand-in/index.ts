// The notes of the made-up organization, for trying the screens without a
// server. Every Markdown file in it is a note, as on the real one.

import type { Manifest } from '@node-black/client';
import type { PlayedDriver, Seed, World } from '@node-black/client/stand-in';
import manifest from './manifest.json' with { type: 'json' };

const [MINUTE, HOUR, DAY] = [60_000, 3_600_000, 86_400_000];

const notes: PlayedDriver = {
  manifest: manifest as unknown as Manifest,
  /** The real one is in Rust, in `src/edit.rs`. */
  act: ({ action, input }, cx) => {
    const text = cx.text ?? '';
    if (action !== 'add') return {};
    const more = String(input.text).trim();
    const list = /(?:^|\n)[-*] [^\n]*\n*$/.test(text) && /^[-*] /.test(more);
    return { text: `${text.trimEnd()}${text.trim() ? (list ? '\n' : '\n\n') : ''}${more}\n`, said: 'added "{text}"', values: { text: more } };
  },
};

const TEMPLATE = '# Meeting, {{day}}\n\n## Who\n\n## What we decided\n\n- [ ] \n';
const NOTES: [id: string, name: string, folder: string, ago: number, text: string][] = [
  ['ropes', 'Ropes and what they cost.md', 'sams-notes', 25 * MINUTE, '# Ropes and what they cost\n\nThe **long** ones are 48 a piece now. Lee knows somebody in the next harbor, see [launch brief](node:brief).\n\n- [x] Ask for a list\n- [ ] Measure the jetty\n- [ ] Order before the 10th\n\n#boats #money\n'],
  ['winter', 'Winter storage.md', 'sams-notes', 3 * HOUR, '# Winter storage\n\nTwelve boats fit if the two rafts go outside.\n\n| Boat | Where |\n| --- | --- |\n| Small one | Shed |\n| Big one | Hall |\n\nMore about it in [Ropes and what they cost](node:ropes).\n'],
  ['signs', 'Words for the sign.md', 'sams-notes', 2 * DAY, '# Words for the sign\n\n> Please give the boats back dry.\n\nToo stern? [Dana](node:dana) would write it shorter.\n'],
  ['day', '2026-12-24.md', 'journal', 40 * MINUTE, '# Thursday 24 December\n\n- 08:12 Ice on the jetty, salted it\n- 09:40 Noor wants to come by on Friday\n'],
  ['day-before', '2026-12-23.md', 'journal', DAY, '# Wednesday 23 December\n\nNobody on the water. Fixed the lamp.\n'],
  ['november', '2026-11-30.md', 'journal', 24 * DAY, '# Monday 30 November\n\nFirst frost.\n'],
  ['meeting', 'Meeting.md', 'templates', 20 * DAY, TEMPLATE],
];

/** Puts the notes into the made-up organization, and with `many` that many more. */
export function withNotes(world: World, { now, many = 0 }: { now: number; many?: number }): World {
  const folder = (id: string, name: string, parent: string): Seed => ({ id, name, kind: 'folder', parent, by: 'sam', at: now - 25 * MINUTE });
  return {
    ...world,
    drivers: [...world.drivers, notes],
    nodes: [
      ...world.nodes.map((one) => (one.kind === 'file' && /\.md$/.test(one.name) ? { ...one, kind: 'note' } : one)),
      folder('sams-notes', 'notes', 'sam'), folder('templates', 'templates', 'sams-notes'),
      ...NOTES.map(([id, name, parent, ago, text]): Seed => ({ id, name, kind: 'note', parent, by: 'sam', at: now - ago, text, bytes: text.length })),
      ...Array.from({ length: many }, (_, i): Seed => ({ id: `many-${i}`, name: `Note ${i + 1}.md`, kind: 'note', parent: 'sams-notes', by: 'sam', at: now - (i + 5) * 37 * MINUTE, text: `# Note ${i + 1}\n\nAbout the ${['raft', 'lamp', 'crane', 'jetty'][i % 4]}.\n` })),
    ],
  };
}

// Made-up things, only for the workbench.

import { Archive, BookOpenText, CalendarDays, FilePlus2, FileText, Folder, FolderInput, FolderLock, FolderPlus, GitBranch, Inbox, Link2, NotebookText, Pencil, RefreshCw, Reply, Star, Trash2, Upload, UserRoundPlus } from 'lucide-react';
import { type Acts, acts, type Host, type Live, type Person, PickPlace, rename, say, size, type Sync, type Thing } from '../src/index.ts';
import { Art } from './art.tsx';

export const NOW = Date.UTC(2026, 11, 24, 10, 40);
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
export const DAY = 24 * HOUR;
export const ago = (n: number, unit = MINUTE) => NOW - n * unit;
export const HOURS = HOUR;

const PEOPLE: Person[] = [
  { id: 'sam', name: 'Sam', is: 'person' },
  { id: 'dana', name: 'Dana', is: 'person' },
  { id: 'lee', name: 'Lee', is: 'person' },
  { id: 'claude', name: 'Claude', is: 'avatar' },
  { id: 'mika', name: 'Mika Holm', is: 'person' },
  { id: 'noor', name: 'Noor Aziz', is: 'person' },
  { id: 'milo', name: 'Milo Brandt', is: 'person' },
  { id: 'skipper', name: 'Skipper', is: 'avatar' },
];
export const EVERYONE = PEOPLE.map((one) => one.id);

export const host: Host = {
  go: (to) => { location.hash = to; },
  href: (to) => `#${to}`,
  person: (id) => PEOPLE.find((one) => one.id === id) ?? { id, name: id, is: 'person' },
  me: 'sam',
  now: () => NOW,
  timeZone: 'UTC',
  hour12: false,
  device: 'this Mac',
};

export const LONG = 'Minutes of the spring meeting about moving the winter storage from the old boathouse to the new one, including the part where everybody agreed and then changed its mind twice, final copy, signed 2.pdf';

export interface Node {
  id: string;
  name: string;
  kind: 'folder' | 'repository' | 'calendar' | 'inbox' | 'document' | 'picture' | 'pdf' | 'person';
  by: string;
  at: number;
  bytes: number;
  sync: Sync;
  live?: Live;
  seed?: number;
  closed?: true;
  inside?: Node[];
}

export const TREE: Node[] = [
  {
    id: 'code', name: 'code', kind: 'repository', by: 'lee', at: ago(2, HOUR), bytes: 184e6, sync: 'always', live: { tone: 'trouble', text: '1 of 2 pull requests is failing' },
    inside: [
      { id: 'src', name: 'src', kind: 'folder', by: 'lee', at: ago(2, HOUR), bytes: 16e3, sync: 'always', inside: [] },
      { id: 'cargo', name: 'Cargo.toml', kind: 'document', by: 'dana', at: ago(6, DAY), bytes: 640, sync: 'always' },
    ],
  },
  { id: 'contracts', name: 'contracts', kind: 'folder', by: 'dana', at: ago(20, DAY), bytes: 3.2e6, sync: 'here', inside: [{ id: 'lease', name: 'lease 2026.pdf', kind: 'pdf', by: 'dana', at: ago(20, DAY), bytes: 2.3e6, sync: 'here' }] },
  { id: 'interviews', name: 'interviews', kind: 'folder', by: 'sam', at: ago(4, HOUR), bytes: 0, sync: 'online', inside: [] },
  { id: 'launch', name: 'launch', kind: 'calendar', by: 'dana', at: ago(26), bytes: 99e3, sync: 'always', live: { tone: 'quiet', text: 'Launch call today at 15:00' }, inside: [] },
  { id: 'hero', name: 'harbor at dusk.png', kind: 'picture', by: 'dana', at: ago(5, HOUR), bytes: 8.4e6, sync: 'always', seed: 7 },
  { id: 'brief', name: 'launch brief.md', kind: 'document', by: 'claude', at: ago(3), bytes: 3900, sync: 'always', live: { tone: 'quiet', text: 'Claude is editing' } },
  { id: 'survey', name: 'survey.pdf', kind: 'pdf', by: 'sam', at: ago(1, HOUR), bytes: 48e6, sync: 'here', live: { tone: 'moving', text: 'Sending, 31 of 48 MB', progress: 0.64 } },
  { id: 'budget', name: 'budget.md', kind: 'document', by: 'dana', at: ago(2, DAY), bytes: 2200, sync: 'here', live: { tone: 'attention', text: 'Two versions, pick one' } },
  { id: 'minutes', name: LONG, kind: 'pdf', by: 'lee', at: ago(240, DAY), bytes: 320e3, sync: 'online' },
  { id: 'legal', name: 'legal', kind: 'folder', by: 'dana', at: ago(18, DAY), bytes: 0, sync: 'online', closed: true },
];

export const PICTURES: Node[] = Array.from({ length: 50_000 }, (_, i) => ({
  id: `img-${i}`, name: `IMG_${String(i + 1).padStart(5, '0')}.jpg`, kind: 'picture', by: i % 7 ? 'sam' : 'lee', at: ago(2800 - i / 20, DAY), bytes: 24e5 + ((i * 7919) % 39e5), sync: i % 41 ? 'online' : 'here', seed: i,
}));

const ICONS = { folder: Folder, repository: GitBranch, calendar: CalendarDays, inbox: Inbox, document: NotebookText, picture: FileText, pdf: BookOpenText, person: Folder };
export const drawNode = (one: Node): Thing => ({
  id: one.id,
  name: one.name,
  icon: one.closed ? FolderLock : ICONS[one.kind],
  picture: one.seed === undefined ? undefined : <Art seed={one.seed} />,
  cover: one.seed === undefined ? undefined : <Art seed={one.seed} />,
  live: one.closed ? { tone: 'quiet', text: 'No access' } : one.live,
  note: `${host.person(one.by).name} · ${one.bytes ? size(one.bytes) : 'Empty'}`,
  sync: one.closed ? undefined : one.sync,
  holds: one.inside !== undefined,
  dim: one.closed,
});

const quietly = (what: string) => () => say(what, () => {});
export const node = acts<Node>()('node', {
  open: { label: 'Open', keys: 'Enter', command: (on) => `nbk open "${on.name}"`, does: (on) => { say(`Opened ${on.name}`); } },
  share: { label: 'Share', icon: UserRoundPlus, command: (on) => `nbk share "${on.name}"`, does: quietly('Shared') },
  always: { label: 'Always sync', icon: RefreshCw, on: (on) => on.sync === 'always', command: (on) => `nbk sync "${on.name}" --always`, does: quietly('Kept on this Mac') },
  copy: { label: 'Copy link', icon: Link2, command: (on) => `nbk link "${on.name}"`, does: quietly('Link copied') },
  rename: { label: 'Rename', icon: Pencil, keys: 'F2', command: (on) => `nbk move "${on.name}" …`, does: (on) => rename(on.id, (name) => say(`Renamed to ${name}`, () => {})) },
  move: { label: 'Move', icon: FolderInput, not: (on) => (on.kind === 'repository' ? 'Needs Admin' : undefined), command: (on) => `nbk move "${on.name}" …`, does: quietly('Moved') },
  trash: { label: 'Move to trash', icon: Trash2, keys: 'Backspace', command: (on) => `nbk delete "${on.name}"`, does: (on) => { say(`${on.name} is in the trash`, () => {}); } },
});
export const nodeActs: Acts<Node> = [node.open, node.share, '-', node.always, '-', node.copy, node.rename, node.move, '-', node.trash];

export const adding = acts()('add', {
  files: { label: 'Files from this Mac', icon: Upload, does: quietly('Added') },
  folder: { label: 'Folder', icon: FolderPlus, does: quietly('Made a folder') },
  document: { label: 'Document', icon: FilePlus2, does: quietly('Made a document') },
});

export const mailActs = acts<{ id: string; name: string }>()('mail', {
  reply: { label: 'Reply', icon: Reply, keys: 'R', does: quietly('Replied') },
  star: { label: 'Star', icon: Star, keys: 'S', on: () => false, does: quietly('Starred') },
  archive: { label: 'Archive', icon: Archive, keys: 'E', does: (on) => { say(`Archived ${on.name}`, () => {}); } },
  trash: { label: 'Move to trash', icon: Trash2, keys: 'Backspace', does: quietly('In the trash') },
});

const places = (id: string) => (id === 'root'
  ? [{ id: 'projects', name: 'projects', icon: Folder, holds: true }, { id: 'photos', name: 'photos', icon: Folder, holds: true }, { id: 'legal', name: 'legal', icon: FolderLock, holds: true, not: 'No access' }, { id: 'support', name: 'support', icon: Inbox, holds: true, not: 'Not a folder' }]
  : [{ id: 'contracts', name: 'contracts', icon: Folder, holds: true }, { id: 'readme', name: 'README.md', icon: NotebookText, holds: false, not: 'A file' }]);
export function MovePlace({ onClose }: { onClose: () => void }) {
  return (
    <PickPlace
      title="Move README.md" lead={{ icon: NotebookText }} does="Move here" inside={places} onClose={onClose}
      start={[{ id: 'root', name: 'Tidewater', holds: true, not: 'It is here now' }]}
      onPick={(place) => say(`README.md is now in ${place.name}`, () => {})}
    />
  );
}

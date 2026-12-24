import {
  ArrowRight, CloudOff, FilePlus2, FolderInput, FolderPlus, KeyRound, Link2, Pencil, RefreshCw, Trash2, Upload, UserRoundPlus,
} from 'lucide-react';
import type { Choice } from '../../shared/menu.tsx';
import { device } from '../../shared/marks.tsx';
import type { Item } from '../../data/types.ts';
import { get, pathOf, setSync, trash } from '../../shared/store.ts';
import { href } from '../../shared/router.ts';
import { say } from '../../shared/toast.tsx';

export interface Doing {
  open: (item: Item) => void;
  rename: (item: Item) => void;
  move: (item: Item) => void;
  share: (item: Item) => void;
}

const quoted = (path: string) => (/[\s,'"]/.test(path) ? `"${path}"` : path);

export function ask(item: Item) {
  say(`Asked. Dana gets one notice about ${item.name}.`);
}

/** Everything that can be done to one thing, in one list. The command line has
 * the same list, so every choice knows its command. */
export function choicesFor(item: Item, doing: Doing): Choice[] {
  const path = quoted(pathOf(item.id));
  const copy: Choice = {
    id: 'copy', label: 'Copy link', icon: Link2, command: `nbk link ${path}`,
    does: () => {
      navigator.clipboard?.writeText(`${location.origin}/${href(pathOf(item.id))}`).catch(() => {});
      say('Link copied. It keeps working if this is moved or renamed.');
    },
  };
  if (item.closed) {
    return [{ id: 'ask', label: 'Ask for access', icon: KeyRound, command: `nbk ask ${path}`, does: () => ask(item) }, copy];
  }
  const always = item.sync === 'always';
  const parent = get(item.parent ?? 'root');
  const person = item.kind === 'person' || item.kind === 'avatar';
  const out: Choice[] = [
    { id: 'open', label: 'Open', icon: ArrowRight, keys: '↵', command: `nbk open ${path}`, does: () => doing.open(item) },
    { id: 'share', label: 'Share', icon: UserRoundPlus, command: `nbk share ${path}`, does: () => doing.share(item) },
    '-',
    {
      id: 'always', label: 'Always sync', icon: RefreshCw, checked: always,
      command: `nbk sync ${path} ${always ? '--as-used' : '--always'}`,
      does: () => {
        const before = item.sync;
        setSync(item.id, always ? 'here' : 'always');
        say(always ? `${item.name} may be cleared to make room` : `${item.name} is kept on ${device()}`, () => setSync(item.id, before));
      },
    },
  ];
  if (item.sync !== 'online') {
    out.push({
      id: 'clear', label: `Remove from ${device()}`, icon: CloudOff, command: `nbk sync ${path} --online`,
      does: () => {
        const before = item.sync;
        setSync(item.id, 'online');
        say(`${item.name} is still in ${parent.name}, and opening it brings it back`, () => setSync(item.id, before));
      },
    });
  }
  out.push('-', copy);
  if (person || item.parent === null) return out;
  out.push(
    { id: 'rename', label: 'Rename', icon: Pencil, keys: 'F2', command: `nbk move ${path} …`, does: () => doing.rename(item) },
    { id: 'move', label: 'Move', icon: FolderInput, command: `nbk move ${path} …`, does: () => doing.move(item) },
    '-',
    { id: 'trash', label: 'Move to trash', icon: Trash2, keys: '⌫', command: `nbk delete ${path}`, does: () => remove(item) },
  );
  return out;
}

export function remove(item: Item) {
  if (item.parent === null || item.closed || item.kind === 'person' || item.kind === 'avatar') return;
  say(`${item.name} is in the trash`, trash(item.id));
}

/** What the Add button offers. */
export function addingTo(item: Item, does: { folder: () => void; document: () => void; upload: () => void }): Choice[] {
  const path = quoted(pathOf(item.id));
  if (item.id === 'users') {
    return [
      { id: 'invite', label: 'Invite someone', icon: UserRoundPlus, command: 'nbk invite …', does: () => say('Inviting is not drawn yet') },
    ];
  }
  return [
    { id: 'upload', label: `Files from ${device()}`, icon: Upload, command: `nbk add … ${path}`, does: does.upload },
    { id: 'folder', label: 'Folder', icon: FolderPlus, command: `nbk new folder ${path}`, does: does.folder },
    { id: 'document', label: 'Document', icon: FilePlus2, command: `nbk new document ${path}`, does: does.document },
  ];
}

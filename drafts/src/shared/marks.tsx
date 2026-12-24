import {
  BookOpenText, CalendarDays, FileText, Folder, FolderLock, GitBranch, Inbox, Mail, NotebookText, Ticket,
} from 'lucide-react';
import type { CSSProperties } from 'react';
import type { Item, Kind, Sync } from '../data/types.ts';
import { user } from '../data/people.ts';
import { Art } from './art.tsx';

export const device = () => (innerWidth < 700 ? 'this phone' : 'this Mac');

export const where = (sync: Sync): string =>
  ({ online: 'Online', here: `On ${device()}`, always: 'Always synced' })[sync];

export const whereLong = (sync: Sync): string =>
  ({
    online: 'Online. Opening it needs a connection.',
    here: `On ${device()}, because you used it. It may be cleared to make room.`,
    always: `Kept on ${device()}, and works without a connection.`,
  })[sync];

/** Where a thing is. A ring that fills up: empty, half, full. While something
 * is moving, the ring is the progress. */
export function Where({ sync, progress }: { sync: Sync; progress?: number }) {
  if (progress !== undefined) {
    const round = 2 * Math.PI * 5;
    return (
      <svg className="where moving" viewBox="0 0 14 14" role="img" aria-label={`Moving, ${Math.round(progress * 100)}%`}>
        <circle cx="7" cy="7" r="5" className="track" />
        <circle cx="7" cy="7" r="5" className="done" strokeDasharray={`${round * progress} ${round}`} transform="rotate(-90 7 7)" />
      </svg>
    );
  }
  return (
    <svg className={`where ${sync}`} viewBox="0 0 14 14" role="img" aria-label={where(sync)}>
      <circle cx="7" cy="7" r="5" className="ring" />
      {sync === 'here' && <path d="M2 7a5 5 0 0 0 10 0Z" className="fill" />}
      {sync === 'always' && <circle cx="7" cy="7" r="5" className="fill" />}
    </svg>
  );
}

/** A person is round. An avatar, which is an account for an AI, is not. */
export function Face({ id, size = 24, ring = false }: { id: string; size?: number; ring?: boolean }) {
  const { name, is } = user(id);
  const style: CSSProperties = { width: size, height: size, fontSize: size * 0.42 };
  return (
    <span className={`face ${is}${ring ? ' ring' : ''}`} style={style} title={name}>
      {name.slice(0, 1)}
    </span>
  );
}

export function Faces({ ids, size = 24 }: { ids: string[]; size?: number }) {
  return (
    <span className="faces">
      {ids.slice(0, 4).map((id) => <Face key={id} id={id} size={size} />)}
      {ids.length > 4 && <span className="more">+{ids.length - 4}</span>}
    </span>
  );
}

const ICONS = {
  folder: Folder,
  picture: FileText,
  markdown: NotebookText,
  text: FileText,
  pdf: BookOpenText,
  repository: GitBranch,
  calendar: CalendarDays,
  event: Ticket,
  inbox: Inbox,
  message: Mail,
} satisfies Partial<Record<Kind, typeof Folder>>;

export function KindIcon({ item, size = 18 }: { item: Item; size?: number }) {
  if (item.kind === 'person' || item.kind === 'avatar') return <Face id={item.id.replace(/^u-/, '')} size={size + 4} />;
  if (item.kind === 'picture') return <span className="thumb" style={{ width: size + 4, height: size + 4 }}><Art seed={item.seed} /></span>;
  const Icon = item.closed ? FolderLock : ICONS[item.kind];
  return <Icon size={size} strokeWidth={1.6} aria-hidden />;
}

export const KIND: Record<Kind, string> = {
  folder: 'Folder',
  picture: 'Picture',
  markdown: 'Document',
  text: 'Text',
  pdf: 'PDF',
  repository: 'Repository',
  calendar: 'Calendar',
  event: 'Event',
  inbox: 'Inbox',
  message: 'Message',
  person: 'Person',
  avatar: 'Avatar',
};

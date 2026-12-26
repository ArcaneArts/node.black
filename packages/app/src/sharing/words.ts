import type { Entry, Has, Level } from '@node-black/client';
import type { Option } from '@node-black/ui';

export const LEVEL: Record<Level, string> = { read: 'Read', write: 'Write', admin: 'Admin' };
export const RANK: Record<Level, number> = { read: 1, write: 2, admin: 3 };

/** What each level lets someone do, said for what is being shared. */
export function levelsFor(node: Pick<Entry, 'kind' | 'holds_nodes'>, not?: (level: Level) => string | undefined): Option<Level>[] {
  const inside = node.holds_nodes || node.kind === 'user';
  return [
    { id: 'read', name: 'Read', note: inside ? 'Open and download everything inside' : 'Open and download it', not: not?.('read') },
    { id: 'write', name: 'Write', note: inside ? 'Also add, change, comment, and move to the trash' : 'Also change it, comment, and move it to the trash', not: not?.('write') },
    { id: 'admin', name: 'Admin', note: 'Also decide who has access, and delete for good', not: not?.('admin') },
  ];
}

/** A name inside a sentence. A very long one would drown the sentence. */
export const called = (node: Pick<Entry, 'name' | 'holds_nodes'>): string => (node.name.length > 32 ? (node.holds_nodes ? 'this folder' : 'this') : node.name);

/** Everybody who sees what an avatar sees, and could not open this without it. */
export const letIn = (has: Pick<Has, 'connects'>, open: ReadonlySet<string>): string[] => has.connects.filter((one) => !open.has(one.id)).map((one) => one.name);

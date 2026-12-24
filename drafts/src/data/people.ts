import type { User } from './types.ts';

/** The drafts are seen through this person's eyes. */
export const ME = 'sam';

export const USERS: User[] = [
  { id: 'sam', name: 'Sam', is: 'person', now: 'root' },
  { id: 'dana', name: 'Dana', is: 'person', now: 'api' },
  { id: 'lee', name: 'Lee', is: 'person' },
  { id: 'claude', name: 'Claude', is: 'avatar', now: 'brief' },
];

const byId = new Map(USERS.map((u) => [u.id, u]));

/** Adds people only one screen needs. */
export function know(more: User[]) {
  for (const one of more) byId.set(one.id, one);
}

export function user(id: string): User {
  return byId.get(id) ?? { id, name: id, is: 'person' };
}

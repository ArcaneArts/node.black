// The accounts while the page is open, and everything that can be done to one.

import { useSyncExternalStore } from 'react';
import { NOW } from '../../data/time.ts';
import { user } from '../../data/people.ts';
import type { Share } from '../../data/types.ts';
import { sharesAt, sharesOn } from '../../shared/store.ts';
import { say } from '../../shared/toast.tsx';
import { type Account, accountFor, type Change, type Connection, type Device } from './data.ts';
import { flat, levelOf, mapOf, within } from './reach.ts';

const accounts = new Map<string, Account>();
const listeners = new Set<() => void>();

function get(id: string, pretend: string | null): Account {
  const key = `${id}?${pretend ?? ''}`;
  const now = accounts.get(key) ?? accountFor(id, pretend);
  accounts.set(key, now);
  return now;
}

export interface Doing {
  account: Account;
  edit: (change: Partial<Account>) => void;
  connection: (id: string, change: Partial<Connection>) => void;
  device: (id: string, change: Partial<Device>) => void;
  add: (one: Connection) => void;
}

export function useAccount(id: string, pretend: string | null): Doing {
  const account = useSyncExternalStore(
    (tell) => {
      listeners.add(tell);
      return () => listeners.delete(tell);
    },
    () => get(id, pretend),
  );
  const edit = (change: Partial<Account>) => {
    accounts.set(`${id}?${pretend ?? ''}`, { ...get(id, pretend), ...change });
    for (const tell of listeners) tell();
  };
  return {
    account,
    edit,
    connection: (which, change) => edit({ connections: get(id, pretend).connections.map((one) => (one.id === which ? { ...one, ...change } : one)) }),
    device: (which, change) => edit({ devices: get(id, pretend).devices.map((one) => (one.id === which ? { ...one, ...change } : one)) }),
    add: (one) => edit({ connections: [...get(id, pretend).connections, one] }),
  };
}

/** How the person looking stands to the account. */
export type Eyes =
  /** Their own account, or an avatar they look after. */
  | 'keeper'
  /** They manage users, and see the account without the files. */
  | 'manager'
  /** They share folders with this avatar, and see what it does there. */
  | 'watcher'
  /** Anyone else. */
  | 'other';

export function standing(who: string, viewer: string): Eyes {
  if (who === viewer) return 'keeper';
  if (user(who).is === 'avatar') {
    if (keepers(who).includes(viewer)) return 'keeper';
    return given(who).some((one) => levelOf(viewer, one.on)) ? 'watcher' : 'other';
  }
  return levelOf(viewer, 'users') === 'admin' ? 'manager' : 'other';
}

/** Who can connect AIs to an avatar, and so can see what it sees. */
export const keepers = (who: string): string[] => sharesOn(`u-${who}`).filter((one) => one.level === 'admin').map((one) => one.who);

/** Every folder that was shared with someone, on the folder itself. */
export const given = (who: string): Share[] => flat(mapOf(who, who)).flatMap((one) => sharesAt(one.id)).filter((one) => one.who === who);

/** Folders that keep someone out who can still get in, by connecting an AI to
 * this avatar. */
export const waysIn = (who: string): { who: string; on: string }[] =>
  flat(mapOf(who, who)).filter((one) => !within(one.id, `u-${who}`) && levelOf(who, one.id))
    .flatMap(({ id }) => keepers(who).filter((one) => !levelOf(one, id)).map((one) => ({ who: one, on: id })));

export const quoted = (text: string) => `"${text.length > 40 ? `${text.slice(0, 40)}…` : text}"`;

export function cutOff(doing: Doing, one: Connection) {
  const { cut: _, ...open } = one;
  if (one.cut) {
    doing.edit({ connections: doing.account.connections.map((other) => (other.id === one.id ? open : other)) });
    say(`${one.name} is back, with what it had before`);
    return;
  }
  doing.connection(one.id, { cut: true });
  say(`${one.name} is cut off`, () => doing.edit({ connections: doing.account.connections }));
}

export interface Undoing {
  /** What goes back, and what stays because someone else changed it since. */
  back: Change[];
  left: Change[];
}

export function undoing(changes: Change[], from: number): Undoing {
  const after = changes.filter((one) => one.at >= from && one.at <= NOW);
  const left = after.filter((one) => one.since);
  return { back: after.filter((one) => !one.since), left: left.filter((one, i) => left.findIndex((other) => other.name === one.name) === i) };
}

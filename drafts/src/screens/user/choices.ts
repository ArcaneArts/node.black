import {
  ArrowRight, FolderOpen, History, KeyRound, Link2, Lock, LockOpen, LogOut, Plug, Power, SlidersHorizontal, Undo2, Unplug, UserRoundPlus, UserRoundX, VenetianMask,
} from 'lucide-react';
import { user } from '../../data/people.ts';
import { clock, count } from '../../data/time.ts';
import type { Choice } from '../../shared/menu.tsx';
import { pathOf } from '../../shared/store.ts';
import { say } from '../../shared/toast.tsx';
import { quoted } from './account.ts';
import type { Connection, Device } from './data.ts';
import type { Spot } from './reach.ts';

/** Everything that can be done to one connection. */
export function connectionChoices(one: Connection, who: string, does: {
  change?: (() => void) | undefined;
  opened?: (() => void) | undefined;
  undo?: (() => void) | undefined;
  cut: () => void;
  /** The whole account is off, so one connection cannot come back. */
  off: boolean;
}): Choice[] {
  const name = quoted(one.name);
  const out: Choice[] = [];
  if (does.opened) out.push({ id: 'opened', label: 'See what it opened', icon: History, command: `nbk log ${who} --through ${name}`, does: does.opened });
  if (does.change && !one.cut) out.push({ id: 'change', label: 'Change what it can reach', icon: SlidersHorizontal, command: `nbk connection ${name} --only … --as …`, does: does.change });
  const first = one.changes[0];
  if (does.undo && first && one.undone === undefined) {
    out.push({ id: 'undo', label: `Undo all since ${clock(first.at)}`, icon: Undo2, command: `nbk undo --through ${name} --since ${clock(first.at)}`, does: does.undo });
  }
  if (does.off) return out;
  if (out.length > 0) out.push('-');
  out.push(one.cut
    ? { id: 'back', label: 'Let it back in', icon: Plug, command: `nbk connection ${name} --on`, does: does.cut }
    : { id: 'cut', label: 'Cut off', icon: Unplug, command: `nbk connection ${name} --off`, does: does.cut });
  return out;
}

/** Everything that can be done about one folder on the map. */
export function spotChoices(spot: Spot, { times, lit, opened, open, toggle, share }: {
  times: number;
  lit: boolean;
  opened?: (() => void) | undefined;
  open?: (() => void) | undefined;
  toggle?: (() => void) | undefined;
  share?: (() => void) | undefined;
}): Choice[] {
  const path = quoted(pathOf(spot.id));
  const out: Choice[] = [];
  if (opened && times > 0) out.push({ id: 'opened', label: `See the ${count(times, 'time')} it was here`, icon: History, command: `nbk log ${path}`, does: opened });
  if (open) out.push({ id: 'open', label: 'Open', icon: ArrowRight, command: `nbk open ${path}`, does: open });
  if (share) out.push({ id: 'share', label: 'Share', icon: UserRoundPlus, command: `nbk share ${path}`, does: share });
  if (toggle) {
    if (out.length > 0) out.push('-');
    out.push(lit
      ? { id: 'close', label: 'Close this folder to it', icon: Lock, command: `nbk connection … --except ${path}`, does: toggle }
      : { id: 'let', label: 'Let it in here', icon: LockOpen, command: `nbk connection … --also ${path}`, does: toggle });
  }
  return out;
}

export const deviceChoices = (one: Device, signOut: () => void): Choice[] => [
  { id: 'out', label: 'Sign out', icon: LogOut, command: `nbk device ${quoted(one.name)} --sign-out`, does: signOut },
];

/** Everything that can be done to the account itself. */
export function accountChoices(who: string, off: boolean, can: {
  link: string;
  files?: (() => void) | undefined;
  key?: (() => void) | undefined;
  share?: (() => void) | undefined;
  actAs?: (() => void) | undefined;
  power?: (() => void) | undefined;
  remove?: (() => void) | undefined;
}): Choice[] {
  const { name } = user(who);
  const path = `/users/${who}`;
  const out: Choice[] = [];
  if (can.files) out.push({ id: 'files', label: 'Open folder', icon: FolderOpen, command: `nbk open ${path}`, does: can.files });
  if (can.key) out.push({ id: 'key', label: 'Make a key for a script', icon: KeyRound, command: `nbk key ${path}`, does: can.key });
  if (can.share) out.push({ id: 'share', label: 'Who can connect AIs', icon: UserRoundPlus, command: `nbk share ${path}`, does: can.share });
  out.push({
    id: 'copy', label: 'Copy link', icon: Link2, command: `nbk link ${path}`,
    does: () => {
      navigator.clipboard?.writeText(`${location.origin}/${can.link}`).catch(() => {});
      say('Link copied');
    },
  });
  if (can.actAs || can.power || can.remove) out.push('-');
  if (can.actAs) out.push({ id: 'as', label: `Act as ${name}`, icon: VenetianMask, command: `nbk as ${who}`, does: can.actAs });
  if (can.power) out.push({ id: 'power', label: off ? 'Turn the account back on' : 'Turn the account off', icon: Power, command: `nbk user ${who} ${off ? '--on' : '--off'}`, does: can.power });
  if (can.remove) out.push({ id: 'remove', label: `Remove ${name}`, icon: UserRoundX, command: `nbk user ${who} --remove`, does: can.remove });
  return out;
}

// What removing somebody does, in words, for whoever decides about it.

import type { Removal } from '@node-black/client';
import { count, listed, size } from '@node-black/ui';

/** The most important first. What does not happen is left out. */
export function whatHappens({ user, to, things, bytes, admin_of: runs, closed, shares, connections, avatars }: Removal): { name: string; value: string }[] {
  const named = runs.slice(0, 5).map((one) => one.name);
  const others = runs.length - named.length;
  const folders = [
    ...named, ...(others > 0 ? [count(others, 'other')] : []),
    ...(closed > 0 ? [`${runs.length > 0 ? `${closed.toLocaleString('en')} more` : count(closed, 'folder')} you cannot open`] : []),
  ];
  return [
    { name: `${to.name} gets`, value: things > 0 ? `${count(things, 'thing')}, ${size(bytes)}, in a new folder called "From ${user.name}"` : 'Nothing, because their folder is empty' },
    ...(folders.length > 0 ? [{ name: `${to.name} becomes Admin of`, value: listed(folders, { most: 9 }) }] : []),
    ...(shares > 0 ? [{ name: `${user.name} loses`, value: `access to ${count(shares, 'thing')}` }] : []),
    ...(connections > 0 ? [{ name: 'Cut off', value: count(connections, 'browser, device or AI', 'browsers, devices and AIs') }] : []),
    ...(avatars.length > 0 ? [{ name: 'Avatars', value: `${listed(avatars.map((one) => one.name))} ${avatars.length === 1 ? 'loses' : 'lose'} an AI that ${user.name} connected` }] : []),
  ];
}

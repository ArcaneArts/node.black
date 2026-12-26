// What can be done to every node, whatever its kind, because the core does it.

import { type Entry, nodeOf, targetOf, TOP, useClient } from '@node-black/client';
import { type Action, type Acts, acts, quoted, rename, say, show, useWidth } from '@node-black/ui';
import { ArrowRight, CloudOff, Copy, Download, FolderInput, FolderOpen, FolderPlus, KeyRound, Link2, Palette, Pencil, Pin, RefreshCw, Search, Settings2, Share, Trash2, UserRoundPlus } from 'lucide-react';
import { useMemo } from 'react';
import { go, readRoute, toApp, toRef, toSearch, useRoute, withQuery } from './route.ts';
import { useCallActs } from './call-acts.tsx';
import { sayDone } from './did.ts';
import { customize, hasLook, moreLooks } from './customize.tsx';
import { askWhereToCopy } from './copying.ts';
import { usePins } from './places-side.tsx';
import { pickFolder } from './places.tsx';
import { ForGood } from './trash.tsx';
import { useAddress, useDevice, useKinds, useLinks, useMe, useSetup } from './setup.tsx';

const mayWrite = (node: Entry): string | undefined => (node.level === 'read' ? 'Needs Write' : undefined);
/** The organization and everybody's avatars stay where they are. */
const moves = (node: Entry): boolean => node.level !== null && node.ref !== TOP && node.kind !== 'user' && node.trashed === null;

/** The same actions for rows that stand for a node: `actsOn(useNodeActs(), nodeOf)`. */
export const actsOn = <T,>(all: Acts<Entry>, nodeOf: (one: T) => Entry): Acts<T> => all.map((one) => {
  if (one === '-') return one;
  const { label, command, fits, not, on, more, does, ...rest } = one;
  return {
    ...rest,
    label: typeof label === 'string' ? label : (it: T) => label(nodeOf(it)),
    command: typeof command === 'function' ? (it: T) => command(nodeOf(it)) : command,
    fits: fits && ((it: T) => fits(nodeOf(it))), not: not && ((it: T) => not(nodeOf(it))), on: on && ((it: T) => on(nodeOf(it))), more: more && ((it: T) => more(nodeOf(it))),
    does: (it: T) => does(nodeOf(it)),
  };
});

/** `<ActMenu acts={useNodeActs()} on={node} … />` */
export function useNodeActs(): Acts<Entry> {
  const client = useClient();
  const device = useDevice();
  const address = useAddress();
  const { leadOf, offersOf, kind } = useKinds();
  const { drivers, only } = useSetup();
  const links = useLinks();
  const calls = useCallActs();
  const me = useMe();
  const route = useRoute();
  const pins = usePins();
  // Only the sidebar shows what is pinned.
  const beside = useWidth() !== 'phone' && only === undefined;
  return useMemo(() => {
    const all = acts<Entry>()('node', {
      open: { label: 'Open', icon: ArrowRight, keys: 'Enter', fits: (on) => on.level !== null, command: (on) => `nbk ${on.holds_nodes ? 'ls' : on.bytes === null ? 'do' : 'cat'} ${quoted(targetOf(on))}`, does: (on) => go(address(on)) },
      share: { label: 'Share', icon: UserRoundPlus, fits: (on) => on.level !== null, command: (on) => `nbk share ${quoted(targetOf(on))}`, does: (on) => go(withQuery(route.query, { share: on.ref })) },
      settings: { label: 'Settings', icon: Settings2, fits: (on) => on.ref === TOP && on.level === 'admin', does: () => go('/settings') },
      search: { label: 'Search inside', icon: Search, keys: 'Mod+Shift+F', fits: (on) => on.level !== null && (on.holds_nodes || on.bytes === null), command: (on) => `nbk find … --under ${quoted(targetOf(on))}`, does: (on) => go(toSearch('', on.ref)) },
      ask: {
        label: 'Ask for access', icon: KeyRound, fits: (on) => on.level === null, command: (on) => `nbk op ask_access ref=${quoted(targetOf(on))}`,
        does: (on) => {
          client.do('ask_access', { ref: on.ref });
          say(`Asked. Whoever decides gets one notice about ${on.name}.`);
        },
      },
      pin: {
        label: 'Pin to sidebar', icon: Pin, fits: (on) => beside && on.level !== null && on.ref !== TOP && on.trashed === null && !on.ref.includes('/'),
        on: (on) => pins.has(on.link ?? on.ref), command: (on) => `nbk op set_choices values='{"pins/${nodeOf(on.link ?? on.ref)}": 1}'`,
        does: (on) => { const it = { ref: (on.link ?? on.ref) as Entry['ref'], name: on.name }; if (pins.has(it.ref)) pins.unpin(it); else pins.pin(it); },
      },
      customize: {
        label: 'Customize', icon: Palette, fits: (on) => hasLook(on, kind), not: mayWrite, command: (on) => `nbk look ${quoted(targetOf(on))} …`,
        more: (on) => moreLooks(client, [on], leadOf), does: (on) => customize(client, [on], leadOf),
      },
      always: {
        label: 'Always sync', icon: RefreshCw, fits: (on) => device.keep !== undefined && on.level !== null, on: (on) => device.of(on.ref) === 'always',
        does: (on) => {
          const was = device.of(on.ref) ?? 'online';
          device.keep?.(on.ref, was === 'always' ? 'here' : 'always');
          say(was === 'always' ? (device.files ? `${on.name} leaves ${device.name}, and stays on the server` : `${on.name} may be cleared to make room`) : `${on.name} is kept on ${device.name}`, () => device.keep?.(on.ref, was));
        },
      },
      bring: {
        label: 'Sync a folder here', icon: FolderPlus, fits: (on) => device.bring !== undefined && on.holds_nodes && on.level !== null, not: mayWrite,
        does: (on) => device.bring?.(on.ref),
      },
      files: {
        label: 'Show the files', icon: FolderOpen, fits: (on) => on.level !== null && device.files?.has(on.ref) === true,
        does: (on) => device.files?.show(on.ref),
      },
      clear: {
        label: `Remove from ${device.name}`, icon: CloudOff, fits: (on) => device.keep !== undefined && on.level !== null && device.of(on.ref) !== 'online',
        does: (on) => {
          const was = device.of(on.ref) ?? 'online';
          device.keep?.(on.ref, 'online');
          say(`${on.name} is still there, and opening it brings it back`, () => device.keep?.(on.ref, was));
        },
      },
      download: {
        label: 'Download', icon: Download, fits: (on) => on.level !== null && on.bytes !== null, command: (on) => `nbk get ${quoted(targetOf(on))}`,
        does: (on) => download(client.wire.address({ ref: on.ref }, { download: true }), on.name),
      },
      copy: {
        label: 'Copy link', icon: Link2,
        does: (on) => {
          links.copy(toRef(on.ref), 'Link copied. It keeps working if this is moved or renamed.');
        },
      },
      send: { label: 'Send link', icon: Share, fits: () => links.send !== undefined, does: (on) => links.send?.(toRef(on.ref), on.name) },
      rename: {
        label: 'Rename', icon: Pencil, keys: 'F2', fits: moves, not: mayWrite, command: (on) => `nbk mv ${quoted(targetOf(on))} …`,
        does: (on) => rename(on.ref, (name) => {
          const it = client.do('move', { ref: on.ref, name });
          it.done.then(() => say(`Renamed to ${name}`, it.undo), () => {});
        }),
      },
      move: {
        label: 'Move', icon: FolderInput, fits: moves, not: mayWrite, command: (on) => `nbk mv ${quoted(targetOf(on))} …`,
        does: (on) => pickFolder({
          client, node: on, lead: leadOf(on), leadOf, top: me?.top.ref,
          onPick: (to) => {
            const it = client.do('move', { ref: on.ref, to: to.ref });
            sayDone(`${on.name} is now in ${to.name}`, [it]);
          },
        }),
      },
      copyTo: {
        label: 'Copy to', icon: Copy, fits: (on) => moves(on) && (on.holds_nodes || on.bytes !== null), command: (on) => `nbk cp ${quoted(targetOf(on))} …`,
        does: (on) => askWhereToCopy({ client, nodes: [on], lead: leadOf(on), leadOf, top: me?.top.ref }),
      },
      trash: {
        // What is too large to be kept can only go for good, and that says so.
        label: 'Move to trash', icon: Trash2, keys: 'Backspace', fits: (on) => moves(on) && !on.away?.no_way_back, not: mayWrite, command: (on) => `nbk rm ${quoted(targetOf(on))}`,
        does: (on) => {
          const it = client.do('trash', { ref: on.ref });
          // Whoever is looking at it goes back to where it was, and in an app to all
          // the others.
          const folder = on.above.at(-1);
          const home = readRoute(address(on));
          if (home.is === 'app') { if (route.is === 'app' && route.app === home.app && route.query.get('open') === on.ref) go(toApp(route.app)); }
          else if (folder && location.pathname === address(on).split('?')[0]) go(address({ ...folder, above: on.above.slice(0, -1), kind: 'folder' }));
          sayDone(`${on.name} is in the trash`, [it]);
        },
      },
    });
    const forGood: Action<Entry> = {
      id: 'node.delete', label: 'Delete for good', icon: Trash2, fits: (on) => moves(on) && on.away?.no_way_back === true, not: (on) => (on.level === 'admin' ? undefined : 'There is no room for a copy, so this needs Admin'),
      does: (on) => { show((close) => <ForGood node={on} onClose={close} />); },
    };
    // What a driver adds stands between using a node and moving it.
    const own = drivers.flatMap((one) => Object.entries(one.kinds)).flatMap(([kind, { acts: more = [] }]) =>
      more.map((one) => (one === '-' ? one : { ...one, fits: (on: Entry) => on.kind === kind && on.level !== null && (one.fits?.(on) ?? true) })));
    const offers = drivers.flatMap((one) => one.offers ?? []).map((one): Action<Entry> => ({
      id: `offer.${one.id}`, label: one.label, icon: one.icon, fits: (on) => on.trashed === null && offersOf(on).includes(one), does: (on) => go(address(on, { query: one.id })),
    }));
    return [all.open, all.search, all.share, all.ask, all.settings, '-', all.pin, all.customize, all.always, all.bring, all.files, all.clear, '-', ...offers, ...own, ...calls, '-', all.download, all.copy, all.send, all.rename, all.move, all.copyTo, '-', all.trash, forGood];
  }, [client, device, device.round(), address, drivers, calls, leadOf, offersOf, kind, me?.top.ref, route, pins, beside]);
}

/** Has the browser keep a file. */
export function download(address: string, name: string): void {
  const link = document.createElement('a');
  link.href = address;
  link.download = name;
  link.click();
}

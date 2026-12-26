// The Vaults app: every vault somebody can open, and what is in those that are open
// right now. A vault that asks who somebody is stays closed here until it has asked,
// and closes again by itself. Nothing of it is kept, sent or put into the address.

import { actsOn, type AppScreen, go, replace, toApp, useAddress, useKinds, useNodeActs, useOfflineStrip, useRoute, useSetup, withQuery } from '@node-black/app';
import { type Entry as Node, nodeOf, partOf, refOf, useClient, useList, useNode } from '@node-black/client';
import { Act, ActMenu, type Action, ActRow, Browse, count, Dialog, Find, List, Loading, NotHere, Nothing, PickOne, Screen, Section, say, show, Text, type Thing } from '@node-black/ui';
import { KeyRound, Lock, LockOpen, Plus, Variable } from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useMemo, useReducer, useRef, useState } from 'react';
import { useCovered } from './covered.ts';
import { about, fits, inOrder, NAMES, sectionOf, type Sort } from './entries.ts';
import { newVault } from './make.tsx';
import VaultScreen, { ICONS } from './screen.tsx';
import { Session, type State } from './session.ts';

const HOME = { to: toApp('vaults'), name: 'Vaults' };

export default function VaultsApp({ open }: AppScreen) {
  return open ? <One open={open} /> : <All />;
}

function One({ open }: { open: string }) {
  const { data: node, error } = useNode(refOf(nodeOf(open)));
  if (error) return <Screen title="Vaults" back={HOME}><NotHere name="This vault" /></Screen>;
  if (!node) return <Screen title="Vaults" back={HOME}><Loading /></Screen>;
  return <VaultScreen key={node.ref} node={node} at={partOf(open)} title={node.name} back={HOME} />;
}

/** One session for each vault, for as long as this page is there. Each opens by
 * itself if they showed who they are a moment ago, or if it does not ask. */
function useSessions(nodes: readonly Node[]): (ref: string) => Session | undefined {
  const client = useClient();
  const { auth } = useSetup();
  const all = useRef(new Map<string, { session: Session; inside: number | null }>()).current;
  const [, tell] = useReducer((was: number) => was + 1, 0);
  useEffect(() => {
    for (const node of nodes) {
      const known = all.get(node.ref);
      if (!known) {
        const session = new Session(client, auth, node.ref);
        session.subscribe(tell);
        all.set(node.ref, { session, inside: node.inside });
        void session.open(false);
      } else if (known.inside !== node.inside) {
        // Somebody changed something in it.
        known.inside = node.inside;
        void known.session.look();
      }
    }
    // One that is gone, or closed to them by now, takes along what was in it.
    for (const [ref, { session }] of all) {
      if (nodes.some((one) => one.ref === ref)) continue;
      session.end();
      all.delete(ref);
    }
    tell();
  }, [nodes, client, auth, all]);
  useEffect(() => () => {
    for (const { session } of all.values()) session.end();
    all.clear();
  }, [all]);
  return (ref) => all.get(ref)?.session;
}

const SAYS: Readonly<Record<Exclude<State['at'], 'open'>, string>> = { opening: '', locked: 'Locked', 'no-key': 'Needs your key', waiting: 'Waiting for somebody to let you in' };

/** One line of what is in the open ones. */
interface Line extends Thing {
  vault: Node;
  entry: string;
}

function All() {
  const client = useClient();
  const address = useAddress();
  const strip = useOfflineStrip();
  const { leadOf } = useKinds();
  const nodeActs = useNodeActs();
  const { query } = useRoute();
  const { items, loading } = useList('find', { kind: 'vault' });
  const nodes = useMemo(() => items.filter((one) => one.level !== null && one.trashed === null).toSorted((a, b) => a.name.localeCompare(b.name)), [items]);
  const { data: home } = useNode(refOf(client.me));
  const sessionOf = useSessions(nodes);
  const states = nodes.map((node) => ({ node, state: sessionOf(node.ref)?.get() ?? ({ at: 'opening' } as State) }));
  const guarded = states.filter(({ state }) => state.at === 'open' && state.asks).length;
  const covered = useCovered(guarded > 0);
  const [words, setWords] = useState('');
  // What somebody looked for in one that has just closed closes with it.
  const were = useRef(0);
  useEffect(() => {
    if (guarded < were.current) setWords('');
    were.current = guarded;
  }, [guarded]);

  const seek = words.trim();
  const lines = states.flatMap(({ node, state }) => {
    if (state.at !== 'open' || covered) return [];
    const found = inOrder(state.items).filter((one) => !seek || fits(one.seen, seek));
    return found.map(({ id, seen }): Line => ({ id: `${node.ref} ${id}`, vault: node, entry: id, name: seen.title, note: [about(seen), seen.section && sectionOf(seen)].filter(Boolean).join(' · '), icon: ICONS[seen.sort] }));
  });
  const draw = useCallback(({ vault: _, entry: __, ...thing }: Line): Thing => thing, []);
  const locked = states.filter(({ state }) => state.at === 'locked');
  /** The first one asks. The others hear that somebody has just shown it. */
  const openAll = async () => {
    for (const { node } of locked) {
      const session = sessionOf(node.ref);
      await session?.open(true);
      // They would rather not.
      if (session?.get().at === 'locked' && !(session.get() as { why?: string }).why) return;
    }
  };
  const lockAll = () => { for (const { node, state } of states) if (state.at === 'open' && state.asks) sessionOf(node.ref)?.lockNow(); };

  const writes = nodes.filter((one) => one.level === 'write' || one.level === 'admin');
  const add = (sort: Sort) => {
    const [first] = writes;
    const to = (ref: string | null) => { const node = writes.find((one) => one.ref === ref); if (node) go(address(node, { query: `add=${sort}` })); };
    if (writes.length === 1) to(first?.ref ?? null);
    else show((close) => <Where title={`New ${NAMES[sort].one.toLowerCase()}`} vaults={writes.map((one) => ({ id: one.ref, name: one.name, ...leadOf(one) }))} onPick={(ref) => { close(); to(ref); }} onClose={close} />);
  };
  const needs = () => (writes.length > 0 ? undefined : 'Make a vault first');
  const fresh: Action = { id: 'vaults.new', label: 'New vault', icon: KeyRound, not: () => (home ? undefined : 'Your folder is on its way'), does: () => { if (home) newVault(home); } };
  const adds = [
    { id: 'vaults.login', label: NAMES.login.one, icon: ICONS.login, not: needs, does: () => add('login') },
    { id: 'vaults.variable', label: NAMES.variable.one, icon: Variable, not: needs, does: () => add('variable') },
    { id: 'vaults.note', label: NAMES.note.one, icon: ICONS.note, not: needs, does: () => add('note') },
    '-' as const, fresh,
  ];
  // From the icon of the app.
  const isNew = query.has('new') && !loading && home !== undefined;
  useEffect(() => {
    if (!isNew) return;
    replace(withQuery(query, { new: null }));
    if (writes.length > 0) add('login');
    else if (home) newVault(home);
  }, [isNew]);

  const main = <ActMenu main label="Add" icon={Plus} about="Add" acts={adds} on={undefined} />;
  const page = (children: ReactNode) => <Screen title="Vaults" strip={strip} acts={adds} main={main} tools={guarded > 0 && !covered ? <Act quiet do={{ label: 'Lock all now', icon: Lock, does: lockAll }} /> : undefined}>{children}</Screen>;
  if (loading && nodes.length === 0) return page(<Loading />);
  if (nodes.length === 0) return page(<Nothing title="No vaults yet" icon={KeyRound} act={fresh}>For passwords, passkeys, codes and variables. One that somebody shares with you shows up here too.</Nothing>);
  if (covered) return page(<Nothing icon={Lock} title="Vaults" />);
  const rows = states.filter(({ node }) => !seek || node.name.toLowerCase().includes(seek.toLowerCase())).map(({ node, state }) => ({
    ...leadOf(node), ...(state.at === 'locked' && { icon: Lock }), node, id: node.ref, name: node.name, to: address(node),
    note: node.above.slice(1).map((one) => one.name).join(' / ') || node.above[0]?.name,
    end: state.at !== 'open' ? SAYS[state.at] : state.items.length === 0 ? 'Empty' : count(state.items.length, 'entry', 'entries'),
  }));
  const isAny = states.some(({ state }) => state.at === 'open' && state.items.length > 0);
  return page(
    <>
      <Find label="Find an entry" value={words} onFind={setWords}>{seek ? `${lines.length} found` : ''}</Find>
      {locked.length > 0 && (
        <ActRow>
          <Act do={{ label: locked.length === 1 ? `Open ${locked[0]?.node.name}` : `Open all ${locked.length}`, icon: LockOpen, does: () => { openAll().catch((e: unknown) => say(e instanceof Error ? e.message : String(e))); } }} />
          {seek && <Text quiet small>{locked.length === 1 ? `${locked[0]?.node.name} is locked, so nothing in it is found.` : `${locked.length} vaults are locked, so nothing in them is found.`}</Text>}
        </ActRow>
      )}
      {rows.length > 0 && <Section title="Vaults"><List label="Vaults" rows={rows} acts={actsOn(nodeActs, (row: (typeof rows)[number]) => row.node)} /></Section>}
      {lines.length > 0 ? <Section title="Entries"><Browse label="Entries" lines={2} things={lines} draw={draw} group={({ vault }) => vault.name} onOpen={({ vault, entry }) => go(address(vault, { query: `entry=${encodeURIComponent(entry)}` }))} /></Section>
        : seek && isAny ? <Nothing title="Nothing fits" /> : null}
    </>,
  );
}

/** Which vault something new goes in. */
function Where({ title, vaults, onPick, onClose }: { title: string; vaults: readonly { id: string; name: string }[]; onPick: (ref: string | null) => void; onClose: () => void }) {
  return (
    <Dialog title={title} onClose={onClose}>
      <PickOne label="Vault" options={vaults} value={null} onPick={onPick} />
    </Dialog>
  );
}

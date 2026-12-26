// The Code app: every repository somebody can open, wherever it is.

import { type AppScreen, go, quickNode, toApp, useAddress, useKinds, useNodeActs, useOfflineStrip } from '@node-black/app';
import { type Entry, nodeOf, partOf, pathOf, refOf, type Status, useAskAll, useList, useNode } from '@node-black/client';
import { Ago, Browse, type Column, Loading, NotHere, Nothing, Screen, type Thing } from '@node-black/ui';
import { useCallback, useEffect, useMemo } from 'react';
import Repository from './repository.tsx';

const HOME = { to: toApp('code'), name: 'Code' };

export default function CodeApp({ open }: AppScreen) {
  return open ? <One open={open} /> : <All />;
}

function One({ open }: { open: string }) {
  const { data: node, error } = useNode(refOf(nodeOf(open)));
  if (error) return <Screen title="Code" back={HOME}><NotHere name="This repository" /></Screen>;
  if (!node) return <Screen title="Code" back={HOME}><Loading /></Screen>;
  return <Repository key={node.ref} node={node} at={partOf(open)} title={node.name} back={HOME} />;
}

const where = (node: Entry) => pathOf(node).split('/').slice(0, -1).join('/') || '/';
const waiting = (status: Status | undefined) => status?.stats.find((one) => one.id === 'pulls')?.count ?? 0;

function All() {
  const strip = useOfflineStrip();
  const address = useAddress();
  const acts = useNodeActs();
  const { leadOf, nowOf } = useKinds();
  const { items, loading, more, bringMore } = useList('find', { kind: 'repository' });
  useEffect(() => { if (more && !loading) bringMore(); }, [more, loading, bringMore]);
  const nodes = useMemo(() => items.filter((one) => one.level !== null).toSorted((a, b) => (b.changed ?? 0) - (a.changed ?? 0)), [items]);
  const answers = useAskAll('get_status', nodes.map((one) => ({ ref: one.ref })));
  const statuses = useMemo(() => new Map(nodes.map((one, i) => [one.ref, answers[i]?.data])), [nodes, answers]);
  const draw = useCallback((one: Entry): Thing => ({ ...leadOf(one), id: one.ref, name: one.name, live: nowOf(one, statuses.get(one.ref)), note: where(one) }), [leadOf, nowOf, statuses]);
  const columns = useMemo((): Column<Entry>[] => [
    { id: 'where', name: 'Where', size: 'long', matters: 1, of: where },
    { id: 'pulls', name: 'Pull requests', matters: 2, of: (one) => { const open = waiting(statuses.get(one.ref)); return open > 0 ? `${open} open` : ''; } },
    { id: 'when', name: 'Changed', size: 'short', matters: 3, of: (one) => (one.changed === null ? '' : <Ago at={one.changed} />) },
  ], [statuses]);
  return (
    <Screen title="Code" strip={strip}>
      {loading ? <Loading /> : nodes.length === 0 ? <Nothing title="No repositories yet">Add one to any folder, and it shows up here for everybody who can open it.</Nothing>
        : <Browse label="Repositories" quick={quickNode} things={nodes} draw={draw} columns={columns} acts={acts} onOpen={(one) => go(address(one))} />}
    </Screen>
  );
}

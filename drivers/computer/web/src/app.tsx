// The Computers app: every computer somebody can open, and every job they can see.

import { type AppScreen, go, toApp, useAddress, useMe, useOfflineStrip } from '@node-black/app';
import { type Entry, type JobState, nodeOf, partOf, refOf, useAsk, useAskAll, useClient, useList, useNode } from '@node-black/client';
import { Act, Browse, Find, Loading, NotHere, Nothing, Screen, Status, Tabs, type Thing, useWords } from '@node-black/ui';
import { Monitor, Play, SquareTerminal } from 'lucide-react';
import { useCallback, useMemo, useState } from 'react';
import ComputerPage from './computer.tsx';
import { JobPage } from './job.tsx';
import { JobList } from './jobs.tsx';
import { askWhatToRun } from './start.tsx';
import { aboutOf, inShort, STATES, thereOf } from './words.ts';

type Side = 'computers' | 'jobs';

const HOME = { to: toApp('computers'), name: 'Computers' };

export default function ComputersApp({ at, open }: AppScreen) {
  const [first = '', id] = at.split('/');
  if (first === 'job' && id) return <JobPage key={id} id={id} />;
  if (open) return <One open={open} />;
  return <Lists side={first === 'jobs' ? 'jobs' : 'computers'} />;
}

function One({ open }: { open: string }) {
  const { data: node, error } = useNode(refOf(nodeOf(open)));
  if (error) return <Screen title="Computers" back={HOME}><NotHere name="This computer" /></Screen>;
  if (!node) return <Screen title="Computers" back={HOME}><Loading /></Screen>;
  return <ComputerPage key={node.ref} node={node} at={partOf(open)} title={node.name} back={HOME} />;
}

function Lists({ side }: { side: Side }) {
  const client = useClient();
  const me = useMe();
  const offline = useOfflineStrip();
  // A job needs something to belong to. One's own folder is always there.
  const { data: own } = useAsk('get', me ? { ref: `node:${me.user.id}` } : null);
  const run = { label: 'Run something', icon: Play, not: () => (own ? undefined : 'Your folder is on its way'), does: () => { if (own) askWhatToRun(client, own); } };
  return (
    <Screen title="Computers" strip={offline} main={<Act main do={run} />}>
      <Tabs<Side> label="Which" at={side} onGo={(to) => go(toApp('computers', to === 'jobs' ? 'jobs' : ''))} tabs={[{ id: 'computers', name: 'Computers' }, { id: 'jobs', name: 'Jobs' }]} />
      {side === 'jobs' ? <Jobs run={run} /> : <Computers />}
    </Screen>
  );
}

function Computers() {
  const words = useWords();
  const address = useAddress();
  const { items, loading } = useList('find', { shape: 'machines' });
  const { data: programs } = useAsk('programs', {});
  const abouts = useAskAll('query', items.map((one) => ({ ref: one.ref, query: { kind: 'about', limit: 1 } })));
  const known = useMemo(() => new Map(items.map((one, i) => [one.ref, aboutOf(abouts[i]?.data?.items[0])])), [items, abouts]);
  const there = useMemo(() => new Map((programs ?? []).map((one) => [one.ref, one])), [programs]);
  // Those that are there first, and then by name.
  const sorted = useMemo(() => [...items].sort((a, b) => Number(there.get(b.ref)?.here ?? false) - Number(there.get(a.ref)?.here ?? false) || a.name.localeCompare(b.name)), [items, there]);
  const draw = useCallback((node: Entry): Thing => {
    const it = known.get(node.ref);
    return { id: node.ref, name: node.name, icon: Monitor, live: thereOf(there.get(node.ref), words.ago), note: it ? inShort(it) : undefined };
  }, [known, there, words]);
  if (loading && items.length === 0) return <Loading />;
  if (items.length === 0) return <Nothing title="No computers yet" icon={Monitor}>Add one to a folder, and whoever has Write there can use it.</Nothing>;
  return (
    <Browse
      label="Computers" things={sorted} draw={draw} onOpen={(node) => go(address(node))}
      columns={[
        { id: 'there', name: 'Right now', size: 'long', matters: 9, of: (node: Entry) => { const live = thereOf(there.get(node.ref), words.ago); return live && <Status live={live} />; } },
        { id: 'what', name: 'What it is', size: 'long', matters: 3, of: (node: Entry) => { const it = known.get(node.ref); return it ? inShort(it) : ''; } },
        { id: 'tags', name: 'Tags', size: 'long', matters: 2, of: (node: Entry) => { const it = known.get(node.ref); return it ? [...it.tags, ...it.own].join(', ') : ''; } },
      ]}
    />
  );
}

function Jobs({ run }: { run: { label: string; icon: typeof Play; does: () => void } }) {
  const [text, setText] = useState('');
  const [on, setOn] = useState<Record<string, string>>({});
  const state = on.state as JobState | undefined;
  const { items, loading, more, bringMore } = useList('jobs', { limit: 100, ...(state && { state }) });
  const wanted = text.trim().toLowerCase();
  const shown = useMemo(() => (wanted ? items.filter((job) => `${job.title} ${job.image ?? ''} ${job.who.user?.name ?? ''} ${job.tags.join(' ')}`.toLowerCase().includes(wanted)) : items), [items, wanted]);
  const none = items.length === 0 && !state;
  return (
    <>
      {!none && <Find label="Search jobs" value={text} onFind={setText} on={on} onFilter={setOn} filters={[{ id: 'state', name: 'State', options: STATES }]} />}
      {loading && items.length === 0 ? <Loading />
        : none ? <Nothing title="No jobs yet" icon={SquareTerminal} act={run}>A job runs on whichever computer is free, and what it prints stays here.</Nothing>
        : shown.length === 0 ? <Nothing title="Nothing like that" icon={SquareTerminal} />
        : <JobList jobs={shown} {...(more && { onEnd: bringMore })} />}
    </>
  );
}

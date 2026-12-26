// The page of an app: what it may use, whether the person agreed to that, and
// the locked frame it runs in.

import { type KindScreen, NodeScreen, TextPage, useDevice, useKinds, useMe, useVersions } from '@node-black/app';
import { type Entry, useAsk, useAskAll, useDo, useList } from '@node-black/client';
import { Act, ActRow, Headline, List, Loading, Nothing, Section, Strip, Strong, Text, useWords } from '@node-black/ui';
import { AppWindow, Code, Play, ShieldOff } from 'lucide-react';
import { useMemo, useState } from 'react';
import { canChange, type Place } from '../kit/plan.ts';
import { type App, readApp } from '../kit/read.ts';
import { type Agreed, covers, forgetAgreed, readAgreed, writeAgreed } from './agreed.ts';
import { type Found, placeOf } from './places.ts';
import { Running } from './running.tsx';

const read = (text: string): { app: App } | { wrong: string } => {
  try {
    return { app: readApp(text) };
  } catch (e) {
    return { wrong: (e as Error).message };
  }
};

export default function AppScreen({ node }: KindScreen) {
  const [written, setWritten] = useState(false);
  const show = { label: 'Show how it is written', icon: Code, does: () => setWritten(true) };
  if (written) return <TextPage node={node} what="code" called="App" tools={<Act quiet do={{ label: 'Show the app', icon: Play, does: () => setWritten(false) }} />} />;
  return <Opened node={node} show={show} />;
}

function Opened({ node, show }: { node: Entry; show: { label: string; icon: typeof Code; does: () => void } }) {
  const { data, error, loading } = useAsk('read', { ref: node.ref });
  const text = data?.text;
  const it = useMemo(() => (typeof text === 'string' ? read(text) : null), [text]);
  const tools = <Act quiet do={show} />;
  if (text?.trim() === '') return <NodeScreen node={node} tools={tools}><Empty node={node} /></NodeScreen>;
  if (!it || 'wrong' in it) {
    return (
      <NodeScreen node={node} tools={tools}>
        {loading ? <Loading as="page" /> : it ? <Nothing title="This app has a mistake in it" act={show}>{it.wrong}</Nothing> : <Nothing title="This app cannot be read" act={show}>{error?.message}</Nothing>}
      </NodeScreen>
    );
  }
  return <Asking node={node} app={it.app} rev={data?.rev ?? node.rev ?? 0} tools={tools} />;
}

const FIRST = `export default function App() {
  const [count, setCount] = useState(0);
  return (
    <>
      <Headline><Strong>{count}</Strong> boats counted.</Headline>
      <Act main label="Count one" icon="plus" does={() => setCount(count + 1)} />
    </>
  );
}
`;

/** Somebody made it by hand, and has yet to say what it should do. */
function Empty({ node }: { node: Entry }) {
  const act = useDo();
  const can = node.level === 'write' || node.level === 'admin';
  return (
    <Nothing icon={AppWindow} title="There is nothing in this app yet" {...(can && { act: { label: 'Start with an example', icon: Play, does: () => { act('write', { ref: node.ref, text: FIRST }); } } })}>
      Tell your AI what it should do, and that it is called “{node.name}”. It finds out by itself how to write one.
    </Nothing>
  );
}

function Asking({ node, app, rev, tools }: { node: Entry; app: App; rev: number; tools: React.ReactNode }) {
  const me = useMe();
  const { items: users, loading: findingPeople } = useList('avatars', { limit: 1000 });
  const entries = useAskAll('get', app.uses.map((one) => ({ ref: one.at })));
  const { versions } = useVersions(node);
  const { moment } = useWords();
  const mine = me?.user.id;
  const [agreed, setAgreed] = useState<Agreed | null>(() => null);
  const [asked, setAsked] = useState<string | null>(null);
  if (mine && asked !== mine) {
    setAsked(mine);
    setAgreed(readAgreed(localStorage, mine, node.ref));
  }
  const waiting = !mine || findingPeople || entries.some((one) => one.loading);
  const found = useMemo((): Found[] => {
    const known = { me: mine ?? '', users: new Set(users.map((one) => one.id)), top: me?.top.ref, avatars: me?.users };
    return app.uses.map((use, i) => placeOf(use, entries[i]?.data, known));
  }, [app, entries, users, mine, me]);
  const places = useMemo(() => new Map(found.flatMap(({ use, place }): [string, Place][] => (place ? [[use.name, place]] : []))), [found]);
  const wanted = [...places.values()].map(({ ref, may }) => ({ ref, may }));

  if (waiting || !mine) return <NodeScreen node={node} tools={tools}><Loading as="page" /></NodeScreen>;
  const agree = () => {
    const now = { places: wanted, rev, at: Date.now() };
    writeAgreed(localStorage, mine, node.ref, now);
    setAgreed(now);
  };
  const stop = () => {
    forgetAgreed(localStorage, mine, node.ref);
    setAgreed(null);
  };
  const last = versions.at(-1);
  const names = new Map(users.map((one) => [one.id, one.name]));
  const by = last && (names.get(last.who) ?? 'Somebody');
  // An app that uses nothing can do nothing, so there is nothing to ask.
  if (!(wanted.length === 0 && app.uses.length === 0) && !covers(agreed, wanted)) {
    return (
      <NodeScreen node={node} tools={tools} room="reading">
        <Consent name={node.name} found={found} more={agreed !== null} onAgree={agree} by={last && `Last changed by ${last.who === mine ? 'you' : by}, ${moment(last.at)}.`} />
      </NodeScreen>
    );
  }
  const since = agreed && last && last.rev > agreed.rev && last.who !== mine ? last : undefined;
  return (
    <NodeScreen
      node={node} tools={tools} room="full"
      acts={agreed && wanted.length > 0 ? [{ id: 'applet.stop', label: 'Take back what it may use', icon: ShieldOff, does: stop }] : []}
      // Outside the frame, so no app can draw over it or take it away. In there everything
      // looks like ours, because it is made of our components.
      strip={!since ? <Strip tone="quiet">An app that {last?.who === mine ? 'you' : by ?? 'somebody'} wrote. Never type a code or a key for signing in here.</Strip> : <Strip tone="attention" who={[since.who]} act={{ label: 'All right', does: agree }}>{by} changed this app {moment(since.at)}, after you agreed to it. It can still use only the same places. Never type a code or a key for signing in here.</Strip>}
    >
      <Running key={`${mine} ${JSON.stringify(wanted)}`} node={node} app={app} places={places} me={mine} users={users} />
    </NodeScreen>
  );
}

/** What an app may do in a place, in plain words. */
export const mayDo = (place: Place | undefined, may: 'read' | 'write'): string => {
  const what = { table: 'rows', calendar: 'events', note: 'lines', channel: 'messages' }[place?.kind ?? ''] ?? 'what is in it';
  if (may === 'read' || (place && !canChange(place.kind))) return `Sees ${what}`;
  return place?.kind === 'channel' ? 'Sees messages, and writes some in your name' : `Sees ${what}, and adds, changes and removes them in your name`;
};

/** Two tables can have the same name, and only one of them is what somebody means. */
const whereIs = (entry: Entry): string | undefined => (entry.above.length > 0 ? `In ${entry.above.map((one) => one.name).join(' / ')}` : undefined);
/** What the app calls a place that it cannot use. It can write there what it likes, so
 * it is not to look like something that we say. */
const quoted = (at: string): string => `“${at.length > 60 ? `${at.slice(0, 60)}…` : at}”`;

function Consent({ name, found, more, by, onAgree }: { name: string; found: readonly Found[]; more: boolean; by: string | undefined; onAgree: () => void }) {
  const { leadOf } = useKinds();
  const { name: device } = useDevice();
  const usable = found.filter((one) => one.place);
  const title = name.replace(/\.applet$/i, '');
  return (
    <>
      <Headline><Strong>{title}</Strong> {more ? 'wants to use more than before' : usable.length === 0 ? 'cannot use what it needs' : `wants to use ${usable.length === 1 ? 'one place' : `${usable.length} places`}`}.</Headline>
      <Section>
        <List
          label="What it wants to use"
          rows={found.map(({ use, entry, place, not }) => ({ id: use.name, name: entry && place ? entry.name : quoted(use.at), ...(entry && leadOf(entry)), dim: !place, note: [place && mayDo(place, use.may), entry && place && whereIs(entry), not].filter(Boolean).join('. ') }))}
        />
      </Section>
      <Leaks found={found} />
      <Section>
        <Text quiet>It works with what you can open, and changes something only after you press something in it. It cannot open anything else, send anything out, or share. Your answer is kept on {device}.</Text>
        {by && <Text quiet>{by}</Text>}
      </Section>
      <Section><ActRow><Act main do={{ label: 'Allow this', icon: Play, does: onAgree }} /></ActRow></Section>
    </>
  );
}

/** What one place holds can end up in another, where others can read it. That is
 * the one thing no lock prevents, so it is said. */
function Leaks({ found }: { found: readonly Found[] }) {
  const usable = found.flatMap(({ entry, place }) => (entry && place ? [{ entry, place }] : []));
  const access = useAskAll('get_access', usable.map(({ entry }) => ({ ref: entry.ref })));
  const who = usable.map((_, i) => new Map((access[i]?.data?.users ?? []).map((one) => [one.user.id, one.user.name])));
  const all = usable.flatMap((into, i) => (into.place.may !== 'write' || !canChange(into.place.kind) ? [] : usable.flatMap((from, k) => {
    if (i === k) return [];
    const others = [...(who[i] ?? [])].filter(([id]) => !who[k]?.has(id)).map(([, name]) => name);
    return others.length > 0 ? [{ id: `${i} ${k}`, from: from.entry.name, into: into.entry.name, others }] : [];
  })));
  if (all.length === 0) return null;
  return <Section>{all.map(({ id, from, into, others }) => (
    <Text key={id}>It could copy what is in <Strong>{from}</Strong> into <Strong>{into}</Strong>, where {others.length > 3 ? `${others.slice(0, 2).join(', ')} and ${others.length - 2} others` : others.join(' and ')} could read it.</Text>
  ))}</Section>;
}

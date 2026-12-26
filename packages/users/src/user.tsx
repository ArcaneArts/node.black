// One avatar, whoever comes in to it. The largest part shows what it can reach, and
// what an AI or a key has opened, because that is what goes wrong quietly.

import { go, type KindScreen, NodeScreen, OwnColors, replace, toPath, toRef, useKinds, useRoute, withQuery } from '@node-black/app';
import { type Connection, type Entry, refOf, type Removal, useAsk, useClient, useDo } from '@node-black/client';
import { Act, ActRow, type Acts, acts, Browse, count, Dialog, Facts, Form, Go, Heading, Headline, List, listed, Loading, Mark, Nothing, openMenu, PickPerson, quoted, type Row, say, Section, show, size, Strip, Strong, Text, Used, useWords } from '@node-black/ui';
import { ArrowRight, Folder, KeyRound, Laptop, Link2, Lock, Plug, Plus, Power, SlidersHorizontal, SquareStack, Unplug, UserRoundPlus, UserRoundX } from 'lucide-react';
import { Fragment, useEffect, useMemo, useState } from 'react';
import { type AccountPage, useAccount } from './account.ts';
import { CanOpen } from './can-open.tsx';
import { Connect } from './connect.tsx';
import { WaysInto } from './into.tsx';
import { LetPersonIn, useMayInvite } from './invite.tsx';
import { Reach } from './map.tsx';
import { whatHappens } from './removing.ts';
import { called, covers, flat, insideOf, isLoose, keptOut, type Spot, toSay, used, wayTo, without, withIt } from './reach.ts';
import { SigningIn } from './signing-in.tsx';
import { Zone } from './zone.tsx';
import { UndoLine } from './undo-line.tsx';
import { isIdle, type Way, Ways } from './ways.tsx';

const OFFLINE = 'Needs a connection';

export default function User({ node }: KindScreen) {
  const page = useAccount(node);
  const { user, map, keeps, manages, free, online, programs } = page;
  const { query } = useRoute();
  const folder = { label: 'Open folder', icon: ArrowRight, id: 'user.files', does: () => go(`${location.pathname}?files`) };
  const connect = () => show((close) => <ConnectHere page={page} onClose={close} />);
  const body = !user || !map ? <Loading />
    : !keeps && !manages && !free ? <Member page={page} />
    : query.has('opened') ? <Everything page={page} />
    : <Account page={page} node={node} onConnect={connect} />;
  const opens = query.has('opened');
  return (
    <NodeScreen
      node={node} people={false} {...(node.level !== null && { acts: [folder] })}
      // With none yet, the page itself begins with it.
      {...(keeps && programs.length > 0 && { main: <Act main do={{ label: 'Connect an AI', icon: Plus, not: () => (online ? undefined : OFFLINE), does: connect }} /> })}
      panel={user && map && (keeps || manages || free) && !opens ? { name: 'Avatar', children: <Side page={page} home={node.ref} quota={node.level === 'admin'} onConnect={connect} /> } : null}
    >
      {body}
    </NodeScreen>
  );
}

function ConnectHere({ page, changing, onClose, onDone }: { page: AccountPage; changing?: Connection; onClose: () => void; onDone?: (one: Connection) => void }) {
  const { user, self, mcp, own, said, map, who } = page;
  if (!user || !map) return null;
  return <Connect account={{ user, self, mcp, map, own: (id) => own(id).level, said, holds: insideOf(map, who) }} {...(changing && { changing })} onClose={onClose} onDone={(one) => onDone?.(one)} />;
}

/** What can be done with one connection. The same on its tile and in lists. */
function useConnectionActs(page: AccountPage): Acts<Connection> {
  const act = useDo();
  const { query } = useRoute();
  const { online, free, mcp } = page;
  const not = () => (online ? undefined : OFFLINE);
  return useMemo(() => {
    const all = acts<Connection>()('connection', {
      change: { label: 'Change what it can reach', icon: SlidersHorizontal, fits: (on) => page.keeps && on.on && on.kind === 'key', not, does: (on) => { show((close) => <ConnectHere page={page} changing={on} onClose={close} />); } },
      opened: { label: 'What it opened', icon: ArrowRight, fits: (on) => !free && (on.kind === 'mcp' || on.kind === 'key'), does: (on) => go(withQuery(query, { through: on.id, opened: '' })) },
      cut: {
        label: (on) => (on && !on.on ? 'Let it back in' : on?.kind === 'device' || on?.kind === 'browser' ? 'Sign out' : 'Cut off'), icon: Unplug,
        // There is one AI at a time, so the one before cannot come back beside it.
        fits: (on) => on.on || on.kind !== 'mcp' || !mcp, not, command: (on) => `nbk op set_connection id=${on.id} on=${on.on ? 'false' : 'true'}`,
        does: (on) => {
          const it = act('set_connection', { id: on.id, on: !on.on });
          it.done.then(() => say(on.on ? `${on.name} can reach nothing any more` : `${on.name} is back`, () => { act('set_connection', { id: on.id, on: on.on }); }), () => {});
        },
      },
    });
    return [all.change, all.opened, '-', all.cut];
  }, [act, page, query]);
}

function Account({ page, node, onConnect }: { page: AccountPage; node: Entry; onConnect: () => void }) {
  const act = useDo();
  const { day } = useWords();
  const { query } = useRoute();
  const { who, user, users, me, map, free, self, keeps, manages, online, now, programs, look, said, own, openedOf } = page;
  const mayInvite = useMayInvite();
  const connectionActs = useConnectionActs(page);
  const [asMap, setAsMap] = useState(false);
  const ways: Way[] = free || !user ? [] : programs.map((of) => ({ id: of.id, name: of.name, can: said(of.limits.only).replace(/^e/, 'E'), of }));
  const chosen = ways.find((one) => one.id === query.get('through')) ?? ways[0];
  const one = chosen?.of;
  if (!user || !map) return null;
  const isOff = user.state === 'off';
  const not = () => (online ? undefined : OFFLINE);
  const opened = openedOf.get(one?.id ?? 'self');
  const times = opened?.times ?? 0;
  const least = opened?.by ? used(opened.by, map) : [];
  const given = flat(map).filter((spot) => spot.id !== who && own(spot.id).given && own(spot.id).level);
  const loose = one && one.kind === 'key' && keeps && one.on && isLoose(one.limits.only, least, map);
  const nameOf = (ids: readonly string[]) => listed(ids.map((id) => called(map, id, who)), { most: 3 });
  const reach = (only: readonly string[]): string[] => (only.includes(map.id) ? ['/'] : only.map((id) => refOf(id)));

  const press = (spot: Spot, at: { x: number; y: number }) => {
    const mine = own(spot.id);
    const lit = one && covers(one.limits.only ?? [map.id], map, spot.id);
    openMenu({
      at, about: spot.name, on: undefined, acts: [
        ...(spot.shut ? [] : [{ id: 'spot.open', label: 'Open', icon: ArrowRight, does: () => go(spot.id === who ? `${location.pathname}?files` : toRef(refOf(spot.id))) }]),
        ...(one && one.kind === 'key' && keeps && one.on && !spot.closed && mine.level ? [{
          id: 'spot.toggle', label: lit ? `Close it to ${one.name}` : `Let ${one.name} use it`, icon: lit ? Lock : Plug, not,
          does: () => {
            const before = one.limits.only ?? [map.id];
            const it = act('set_connection', { id: one.id, only: reach(lit ? without(before, map, spot.id) : withIt(before, map, spot.id)) });
            say(lit ? `${spot.name} is closed to ${one.name}` : `${one.name} can use ${spot.name}`, () => { it.done.then(() => act('set_connection', { id: one.id, only: reach(before) }), () => {}); });
          },
        }] : []),
        ...(mine.level && !spot.shut && spot.id !== who ? [{ id: 'spot.share', label: 'Who can open it', icon: UserRoundPlus, does: () => go(withQuery(query, { share: refOf(spot.id) })) }] : []),
      ],
    });
  };

  if (self && programs.length === 0) {
    return (
      <>
        <CanOpen page={page} node={node} />
        <Section title="AIs">
          <Text quiet>No AI works as you. One that you connect can do everything you can. For one that should have less, make an avatar and connect it there.</Text>
          <ActRow><Act main do={{ label: 'Connect an AI', icon: Plug, not, does: onConnect }} /></ActRow>
        </Section>
      </>
    );
  }
  const { change, open, only, decide } = toSay(given, map, own);
  const names = (all: Spot[]) => listed(all.map((spot) => {
    const until = own(spot.id).given?.until;
    // Said once, for the outermost folder that was given.
    const inner = given.some((up) => up.id !== spot.id && wayTo(map, spot.id).includes(up));
    const out = inner ? [] : keptOut(spot, (id) => own(id).level !== null || id === who);
    const except = out.length === 0 ? '' : ` except ${out.length > 2 ? count(out.length, 'folder') : listed(out.map((one) => called(map, one.id, who)))}`;
    return { except: except !== '', text: `${spot.id === map.id ? `everything in ${map.name}` : called(map, spot.id, who)}${except}${until ? ` until ${day(until)}` : ''}` };
    // An "except" comes last, or what follows it would sound left out as well.
  }).toSorted((a, b) => Number(a.except) - Number(b.except)).map((one) => one.text), { most: 4 });
  const same = decide.length === change.length && decide.every((spot) => change.includes(spot));
  const can = [
    ...(change.length > 0 ? [<Fragment key="change">open and change <Mark>{names(change)}</Mark></Fragment>] : []),
    ...(open.length > 0 ? [<Fragment key="open">open <Mark>{names(open)}</Mark></Fragment>] : []),
    ...(only.length > 0 ? [<Fragment key="only">only open <Mark>{names(only)}</Mark></Fragment>] : []),
    ...(decide.length > 0 ? [<Fragment key="decide">decide who gets in{same ? '' : <>to <Mark>{listed(decide.map((spot) => called(map, spot.id, who)), { most: 4 })}</Mark></>}</Fragment>] : []),
  ];
  const gaps = free && !isOff ? flat(map).flatMap((spot) => own(spot.id).through.map((id) => ({ spot, id }))) : [];
  const did = times > 0 && <> In 30 days it <Mark full>opened things {count(times, 'time')}{opened?.more && ' or more'}</Mark>{opened?.by && `, in ${count(opened.by.size, 'folder')}`}.</>;
  const headline = (
    <Headline>
      {isOff ? <><Strong>{user.name}</Strong> is turned off, and can reach nothing until somebody turns it on again.</>
        : one && !one.on ? <><Strong>{one.name}</Strong> is cut off, and can reach nothing.</>
        : one ? <><Strong>{one.name}</Strong> can {one.kind === 'mcp' ? 'do' : one.limits.level === 'read' ? 'open' : 'open and change'} <Mark>{said(one.limits.only)}</Mark>{one.until && ` until ${day(one.until)}`}.{did || (isIdle(one, now) ? ` It has opened nothing since ${day(one.used ?? one.made)}.` : ' It has not opened anything yet.')}</>
        : given.length === 0 ? <><Strong>{user.name}</Strong> can reach <Mark>nothing but {free ? 'its' : 'their'} own folder</Mark>.{free && ' It starts that way.'}</>
        : <><Strong>{user.name}</Strong> can {can.map((one, at) => <Fragment key={one.key}>{at === 0 ? '' : at < can.length - 1 ? ', ' : can.length > 2 ? ', and ' : ' and '}{one}</Fragment>)}.{free ? did : ` What ${user.name} opens is in each folder's own log.`}</>}
    </Headline>
  );
  return (
    <>
      {manages && !keeps && <Strip tone="quiet" title="You see this because you manage avatars.">What {user.name} keeps in their own folder stays closed to you.</Strip>}
      {!free && !one && headline}
      {!free && <CanOpen page={page} node={node} />}
      {ways.length > 0 && (
        <Section title={self ? 'What works as you' : `What works as ${user.name}`}>
          <Ways ways={ways} chosen={chosen?.id ?? ''} now={now} acts={connectionActs} onChoose={(id) => replace(withQuery(query, { through: id }))} />
        </Section>
      )}
      {(free || one) && headline}
      {free && keeps && !isOff && programs.length === 0 && (
        <Strip tone="attention" title={`Nobody comes in as ${user.name} yet.`}>Connect an AI, or let a person in. Until a person does, you look after it.</Strip>
      )}
      {free && given.length === 0 && <Text quiet>Open a folder you decide about, press Share, and add {user.name} the way you would add anybody.</Text>}
      {gaps.map(({ spot, id }) => (
        <Strip key={`${spot.id}-${id}`} tone="attention" act={{ label: 'Look', does: () => go(withQuery(query, { share: refOf(spot.id) })) }}>
          {id === me?.user.id ? 'You are' : `${users.find((each) => each.id === id)?.name ?? 'Somebody'} is`} kept out of {spot.name}, and can get in through {user.name}.
        </Strip>
      ))}
      {(free || one) && (
        <ActRow>
          {loose && one && <Act do={{ label: `Keep only ${nameOf(least).length < 30 && least.length < 3 ? nameOf(least) : least.length === 1 ? 'the folder it used' : `the ${least.length} folders it used`}`, not, does: () => {
            const before = one.limits.only;
            const it = act('set_connection', { id: one.id, only: least.map((id) => refOf(id)) });
            say(`${one.name} keeps only what it used`, () => { it.done.then(() => act('set_connection', { id: one.id, only: before?.map((id) => refOf(id)) ?? ['/'] }), () => {}); });
          } }} />}
          {one && connectionActs.flatMap((each) => (each === '-' || each.id === 'connection.opened' ? [] : [<Act key={each.id} do={{ ...each, ...(each.id === 'connection.change' && { label: 'Change' }) }} on={one} />]))}
          {free && keeps && programs.length === 0 && <Act main do={{ label: 'Connect an AI', icon: Plug, not, does: onConnect }} />}
          {free && keeps && programs.length === 0 && <Act do={{ label: 'Let a person in', icon: Link2, not: () => not() ?? mayInvite, does: () => { show((close) => <LetPersonIn user={user} onClose={close} />); } }} />}
          {free && given[0] && own(given[0].id).level && <Act do={{ label: `Change access to ${given[0].name}`, icon: SlidersHorizontal, not, does: () => go(withQuery(query, { share: refOf(given[0]?.id ?? '') })) }} />}
          {free && manages && <Turn page={page} />}
          {free && keeps && !manages && <CutAll page={page} />}
        </ActRow>
      )}
      {free && <CanOpen page={page} node={node} />}
      {one?.kind === 'key' && (
        <>
          <CanOpen page={page} node={node} through={one} />
          <Section>
            <ActRow><Act do={{ label: asMap ? 'Hide the map' : 'Open or close folders on a map', icon: SquareStack, does: () => setAsMap(!asMap) }} /></ActRow>
            {asMap && <Reach map={map} look={look(one)} label={`What ${one.name} can reach`} onPress={press} />}
          </Section>
        </>
      )}
      {(keeps || manages) && <Undoing key={one?.id ?? 'self'} page={page} through={one?.id} />}
      {(opened?.items.length ?? 0) > 0 && (
        <Section title="Lately" act={<Go quiet to={withQuery(query, { opened: '', ...(one && { through: one.id }) })}>All {opened?.items.length}{opened?.more ? '+' : ''}</Go>}>
          <Lines items={(opened?.items ?? []).slice(0, 6)} />
        </Section>
      )}
    </>
  );
}

/** Turning an avatar off and on. */
function Turn({ page: { user, online } }: { page: AccountPage }) {
  const act = useDo();
  if (!user) return null;
  const off = user.state === 'off';
  return <Act do={{
    label: off ? `Turn ${user.name} on` : `Turn ${user.name} off`, icon: Power, not: () => (online ? undefined : OFFLINE), command: () => `nbk op turn_avatar user=${quoted(user.handle)} on=${off}`,
    does: () => { act('turn_avatar', { user: user.id, on: off }).done.then(() => say(off ? `${user.name} is on again` : `${user.name} is signed out everywhere, and nothing is deleted`, () => { act('turn_avatar', { user: user.id, on: !off }); }), () => {}); },
  }} />;
}

/** For whoever looks after one avatar and does not manage them all: nothing works as
 * it any more, at one press. */
function CutAll({ page: { user, programs, online } }: { page: AccountPage }) {
  const act = useDo();
  const on = programs.filter((one) => one.on);
  if (!user || user.state === 'off' || on.length === 0) return null;
  const set = (to: boolean) => Promise.all(on.map((one) => act('set_connection', { id: one.id, on: to }).done));
  return <Act do={{
    label: `Cut off ${user.name}`, icon: Unplug, not: () => (online ? undefined : OFFLINE),
    does: () => { set(false).then(() => say(`Nothing works as ${user.name} any more`, () => { set(true).catch(() => {}); }), () => {}); },
  }} />;
}

/** What it changed today, and taking that back. */
function Undoing({ page: { who, free, online, now, today }, through }: { page: AccountPage; through: string | undefined }) {
  const act = useDo();
  const by = { user: who, ...(through && { through }) };
  // Not for a person, who has "Undo" for what they do themselves.
  const asks = free || through !== undefined;
  // Only when it did something. How much of that can be taken back, and what
  // others changed since, is for the server to say.
  const { data } = useAsk('activity', asks ? { ...by, limit: 500 } : null);
  const times = useMemo(() => (data?.items ?? []).map((one) => one.at).filter((at) => at >= today).toReversed(), [data, today]);
  const [picked, setPicked] = useState<number | null>(null);
  const first = data?.next || times[0] === undefined ? today : times[0];
  const { data: whole, error } = useAsk('undo_since', asks && times.length > 0 ? { ...by, since: today, preview: true } : null);
  const [undone, setUndone] = useState<{ from: number; many: number; by: number[] } | null>(null);
  const from = undone?.from ?? picked ?? first;
  // Once the hand that pulls it rests.
  const [rests, setRests] = useState(from);
  useEffect(() => {
    const timer = setTimeout(() => setRests(from), 200);
    return () => clearTimeout(timer);
  }, [from]);
  const { data: part } = useAsk('undo_since', whole && picked !== null && !undone ? { ...by, since: rests, preview: true } : null);
  const plan = part ?? whole;
  const all = whole ? whole.changes.length + whole.skipped.length : 0;
  if (times.length === 0 || (!undone && all === 0 && !error)) return null;
  return (
    <UndoLine
      times={times} all={all} from={from} many={undone?.many ?? plan?.changes.length ?? 0} stays={plan?.skipped ?? []} end={now} undone={undone}
      not={online ? error?.message : OFFLINE} to={(ref) => toRef(ref)} onPick={setPicked}
      onUndo={() => {
        act('undo_since', { ...by, since: from }).done.then((did) => {
          setUndone({ from, many: did.changes.length, by: did.by });
          say(`${count(did.changes.length, 'change')} undone${did.skipped.length > 0 ? `, ${did.skipped.length} left alone` : ''}`);
        }, () => {});
      }}
      onPutBack={() => { if (undone) act('undo', { changes: undone.by }).done.then(() => { setUndone(null); say('Everything is back as it was'); }, () => {}); }}
    />
  );
}

type Line = AccountPage['openedOf'] extends ReadonlyMap<string, { items: readonly (infer T)[] }> ? T : never;
const inside = (one: Line) => ((one as Line & { above?: { name: string }[] }).above ?? []).slice(1).map((up) => up.name).join('/');

function Lines({ items }: { items: readonly Line[] }) {
  const { ago } = useWords();
  return <List label="What it opened" rows={items.map((one): Row => ({ id: `${one.ref}-${one.name}`, name: one.name, note: inside(one) || undefined, to: toRef(one.ref), end: `${one.times > 1 ? `${one.times} times, ` : ''}${ago(one.last)}` }))} />;
}

/** Everything it opened in 30 days. */
function Everything({ page }: { page: AccountPage }) {
  const { heading, clock, day } = useWords();
  const { query } = useRoute();
  const { programs, free, user, openedOf } = page;
  const through = free ? undefined : (programs.find((one) => one.id === query.get('through')) ?? programs[0]);
  const { items = [], more = false } = openedOf.get(through?.id ?? 'self') ?? {};
  return (
    <Section title={`What ${through?.name ?? user?.name ?? 'it'} opened`} act={<Go quiet to={withQuery(query, { opened: null })}>Back to the avatar</Go>}>
      {items.length === 0 ? <Nothing title="Nothing in 30 days" /> : (
        <Browse
          label="Opened" things={items} draw={(one) => ({ id: `${one.ref}-${one.name}`, name: one.name, note: inside(one) })} group={(one) => heading(one.last)}
          columns={[
            { id: 'in', name: 'In', size: 'long', matters: 5, of: inside },
            { id: 'times', name: 'Times', size: 'number', matters: 7, of: (one) => one.times.toLocaleString('en') },
            { id: 'last', name: 'Last', matters: 9, of: (one) => clock(one.last) },
          ]}
          onOpen={(one) => go(toRef(one.ref))}
        />
      )}
      {more && <Text quiet>These are the latest 1,000. Older ones are in the log of each folder, since {day(page.today - 30 * 86_400_000)}.</Text>}
    </Section>
  );
}

function Side({ page, home, quota, onConnect }: { page: AccountPage; home: string; quota: boolean; onConnect: () => void }) {
  const { user, who, me, free, keeps, manages, programs, mcp, devices, now } = page;
  const { day, ago } = useWords();
  const connectionActs = useConnectionActs(page);
  const { data: usage } = useAsk('get_usage', quota ? { ref: home } : null);
  const { data: access } = useAsk('get_access', free && page.keeps ? { ref: home } : null);
  if (!user) return null;
  const keepers = (access?.users ?? []).filter((one) => one.level === 'admin' && one.user.id !== who).map((one) => one.user);
  const others = programs.filter((one) => one !== mcp);
  const nameOf = (one: { id: string; name: string }) => (one.id === me?.user.id ? 'You' : one.name);
  const row = (one: Connection): Row & Connection => ({
    ...one, icon: one.kind === 'key' ? KeyRound : one.kind === 'mcp' ? Plug : Laptop, dim: !one.on,
    note: !one.on ? (one.kind === 'device' ? 'Signed out' : 'Cut off') : `${one.made_by.id !== who ? `Made by ${nameOf(one.made_by)}, ` : ''}${one.used === null ? (one.kind === 'browser' ? `signed in ${ago(one.made)}` : 'not used yet') : now - one.used < 120_000 ? 'in use now' : `used ${ago(one.used)}`}`,
  });
  const parts = usage ? [
    // A link takes up nothing, and `0 B` says nothing.
    ...usage.inside.filter((one) => one.bytes > 0).map((one) => ({ id: one.ref, name: one.name, size: one.bytes, to: toRef(one.ref) })),
    ...(usage.now > usage.inside.reduce((sum, one) => sum + one.bytes, 0) ? [{ id: 'files', name: 'Files', size: usage.now - usage.inside.reduce((sum, one) => sum + one.bytes, 0) }] : []),
    ...(usage.old > 0 ? [{ id: 'old', name: 'Old versions', size: usage.old, old: true }] : []), ...(usage.trash > 0 ? [{ id: 'trash', name: 'Trash', size: usage.trash, old: true }] : []),
  ] : [];
  const total = parts.reduce((sum, one) => sum + one.size, 0);
  return (
    <>
      <Heading lead={{ face: who }} name={user.name}>Here since {day(user.made)}</Heading>
      {(keeps || manages) && <WaysInto page={page} onConnect={onConnect} />}
      {free && keeps && others.length > 0 && (
        <Section title="Keys">
          <List label="Connections" rows={others.map(row)} acts={connectionActs} />
        </Section>
      )}
      {free && keepers.length > 0 && <Strip who={keepers.map((one) => one.id)}>{listed(keepers.toSorted((a, b) => Number(b.id === me?.user.id) - Number(a.id === me?.user.id)).map(nameOf))} {keepers.length === 1 && keepers[0]?.id !== me?.user.id ? 'looks' : 'look'} after it, and can see what it sees. That ends when a person signs in to it.</Strip>}
      {usage && <Used limit={usage.quota} parts={parts}><Go quiet to={`${location.pathname}?files`}>Open folder</Go></Used>}
      {usage && usage.quota !== null && total > usage.quota * 0.9 && <Strip tone="attention" title={`${size(Math.max(0, usage.quota - total))} left.`}>New files stop coming in when it is full.</Strip>}
      {devices.length > 0 && <Section title="Devices"><List label="Devices" rows={devices.map(row)} acts={connectionActs} /></Section>}
      {page.self && <SigningIn handle={user.handle} />}
      {page.self && <Zone />}
      {page.self && <OwnColors />}
      {manages && (
        <Section title={`Managing ${user.name}`}>
          <ActRow>
            {!free && <Turn page={page} />}
            <Act do={{ label: 'Quota', icon: SlidersHorizontal, not: () => (page.online ? undefined : OFFLINE), does: () => { show((close) => <Quota name={user.name} home={home} onClose={close} />); } }} />
            <Act do={{ label: `Remove ${user.name}`, icon: UserRoundX, not: () => (!page.online ? OFFLINE : me?.level === 'admin' ? undefined : `Needs an Admin of ${me?.top.name ?? 'the top'}`), does: () => { show((close) => <Remove page={page} onClose={close} />); } }} />
          </ActRow>
        </Section>
      )}
    </>
  );
}

function Quota({ name, home, onClose }: { name: string; home: string; onClose: () => void }) {
  const act = useDo();
  const { data } = useAsk('get_settings', { ref: home });
  const now = data?.quota;
  return (
    <Dialog title={`How much ${name} may store`} onClose={onClose}>
      <Form
        fields={[{ id: 'gb', name: 'Quota', holds: 'number', unit: 'GB', help: 'Leave it empty for no limit.' }]} start={now ? { gb: now / 1e9 } : {}} does="Save" onCancel={onClose}
        onSave={async ({ gb }) => {
          const it = act('set_quota', { ref: home, bytes: typeof gb === 'number' ? Math.round(gb * 1e9) : null });
          await it.done;
          say(typeof gb === 'number' ? `${name} may store ${size(gb * 1e9)}` : `${name} has no limit`, it.undo);
          onClose();
        }}
      />
    </Dialog>
  );
}

/** Removing somebody asks one thing: who gets what they had. Then it says what
 * will happen, before anything does. */
function Remove({ page: { user, users, me }, onClose }: { page: AccountPage; onClose: () => void }) {
  const client = useClient();
  const [[to], setTo] = useState<string[]>([]);
  const [plan, setPlan] = useState<Removal | Error | null>(null);
  const id = user?.id;
  useEffect(() => {
    setPlan(null);
    if (!id || !to) return;
    let wanted = true;
    client.ask('remove_avatar', { user: id, to, preview: true }).then((it) => { if (wanted) setPlan(it); }, (e: Error) => { if (wanted) setPlan(e); });
    return () => { wanted = false; };
  }, [client, id, to]);
  if (!user) return null;
  const not = !to ? 'Pick somebody first' : plan instanceof Error ? plan.message : undefined;
  return (
    <Dialog title={`Remove ${user.name}`} stays onClose={onClose} foot={(
      <>
        <Act do={{ label: 'Cancel', does: onClose }} />
        <Act main do={{ label: `Remove ${user.name}`, not: () => not, does: () => {
          const it = client.do('remove_avatar', { user: user.id, to: to ?? '' });
          it.done.then((did) => { say(did.things > 0 ? `${user.name} is gone, and ${did.to.name} has their things` : `${user.name} is gone`, it.undo); onClose(); go(me ? toRef(me.users) : toPath('/')); }, () => {});
        } }} />
      </>
    )}>
      <Text>Whoever comes in as {user.name} is out at once. History keeps the name, and another avatar gets the things.</Text>
      <PickPerson label="Who gets their things" people={users.filter((one) => one.id !== user.id && one.state !== 'off').map((one) => one.id)} value={to ? [to] : []} onPick={setTo} />
      {plan instanceof Error ? <Strip tone="attention">{plan.message}</Strip> : to && (plan ? <Facts facts={whatHappens(plan)} /> : <Loading />)}
      <Text quiet small>You can take it back right after. A person then signs in again, and an AI stays off until somebody switches it on.</Text>
    </Dialog>
  );
}

const MAY = { read: 'can open it', write: 'can change it', admin: 'decides who gets in' } as const;

/** Somebody else, seen by an ordinary member: who they are, and what you both
 * have. */
function Member({ page: { user, map, own, who, entries } }: { page: AccountPage }) {
  const { day } = useWords();
  const { leadOf } = useKinds();
  if (!user || !map) return null;
  const both = flat(map).filter((spot) => spot.id !== who && own(spot.id).given && own(spot.id).level).toSorted((a, b) => Number(a.id === map.id) - Number(b.id === map.id));
  return (
    <>
      <Heading lead={{ face: who }} name={user.name}>Here since {day(user.made)}</Heading>
      <Section title="What you both have">
        {both.length === 0 ? <Text quiet>Nothing yet. Open a folder and press Share to add {user.name}.</Text> : (
          <List label="What you both have" rows={both.map((spot): Row => ({ ...(entries.get(spot.id) ? leadOf(entries.get(spot.id) as Entry) : { icon: Folder }), id: spot.id, name: spot.id === map.id ? map.name : called(map, spot.id, who), to: toRef(refOf(spot.id)), end: `${user.name} ${MAY[own(spot.id).level ?? 'read']}` }))} />
        )}
      </Section>
      <Text quiet>{user.name}'s own folder is for {user.name} only.</Text>
    </>
  );
}

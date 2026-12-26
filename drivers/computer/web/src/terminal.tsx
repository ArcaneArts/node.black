// The terminals somebody has open on a computer. They go on when nobody looks, so
// this page finds them again, also those that were opened on another device.

import { NodeScreen, useAddress } from '@node-black/app';
import { type Entry, type OpenTerminal, type ProgramHears, type Wire, useAsk, useClient, useDo } from '@node-black/client';
import { Act, type Action, type Acts, Canvas, Loading, Nothing, OneOf, Tabs, useWidth } from '@node-black/ui';
import { Session, type TerminalHandle, TerminalView } from '@node-black/terminal';
import { ClipboardPaste, Plus, Search, Square, SquareTerminal, TextSelect } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { Sides } from './computer.tsx';

/** One that is open on this page. */
interface One {
  key: number;
  session: Session;
  /** What it was called when it was opened here. */
  name: string;
}
let next = 1;

function opens(wire: Wire, node: Entry): (ask: unknown, hears: ProgramHears) => ReturnType<NonNullable<Wire['program']>> {
  return (ask, hears) => {
    if (!wire.program) throw new Error('There is no way to a computer here');
    return wire.program({ ref: node.ref, what: 'terminal', ask }, hears);
  };
}

export function TerminalSide({ node }: { node: Entry }) {
  const client = useClient();
  const writes = node.level === 'write' || node.level === 'admin';
  const { data: there, error } = useAsk('terminals', writes ? { ref: node.ref } : null);
  if (!writes) return <Frame node={node}><Nothing title="A terminal needs Write here" /></Frame>;
  if (!client.wire.program) return <Frame node={node}><Nothing title="A terminal needs a real server" icon={SquareTerminal} /></Frame>;
  // Without the list there can still be a terminal.
  if (!there && !error) return <Frame node={node}><Loading /></Frame>;
  return <Terminals node={node} before={there ?? []} />;
}

function Frame({ node, children }: { node: Entry; children: ReactNode }) {
  const address = useAddress();
  const phone = useWidth() === 'phone';
  return <NodeScreen node={node} back={{ to: address(node), name: node.name }}>{!phone && <Sides node={node} at="terminal" />}{children}</NodeScreen>;
}

function Terminals({ node, before }: { node: Entry; before: readonly OpenTerminal[] }) {
  const client = useClient();
  const address = useAddress();
  const act = useDo();
  const phone = useWidth() === 'phone';
  const open = useMemo(() => opens(client.wire, node), [client, node.ref]);
  const make = (it?: OpenTerminal): One => {
    const session = new Session({ open, id: it?.id });
    if (it) session.title = it.title;
    const key = next;
    next += 1;
    return { key, session, name: `Terminal ${key}` };
  };
  // What was open is there again, and whoever has none came for a new one.
  const [all, setAll] = useState<readonly One[]>(() => (before.length > 0 ? before.map(make) : [make()]));
  // The one they typed in last, on whichever device that was.
  const [at, setAt] = useState(() => all[before.reduce((last, one, i) => (one.used > before[last]!.used ? i : last), 0)]!.key);
  const now = all.find((one) => one.key === at) ?? all[0];
  const handles = useRef(new Map<number, { current: TerminalHandle | null }>());
  const handleOf = (key: number) => {
    const it = handles.current.get(key) ?? { current: null };
    handles.current.set(key, it);
    return it;
  };
  // Only what somebody has looked at here is opened. The others stay where they are.
  const [seen, setSeen] = useState<ReadonlySet<number>>(() => new Set([at]));
  const go = (key: number) => {
    setSeen((was) => new Set(was).add(key));
    setAt(key);
  };
  const latest = useRef(all);
  latest.current = all;
  useEffect(() => () => { for (const one of latest.current) one.session.leave(); }, []);

  const another = () => {
    const one = make();
    setAll((was) => [...was, one]);
    go(one.key);
  };
  const close = (one: One) => {
    const { phase, use, id } = one.session;
    if (phase.at === 'open') one.session.end();
    else if (use && id && phase.at === 'taken') act('end_use', { ref: node.ref, id: use });
    // It takes a moment to say it.
    setTimeout(() => one.session.leave(), 500);
    const left = all.filter((other) => other !== one);
    if (left.length === 0) {
      const first = make();
      setAll([first]);
      return go(first.key);
    }
    setAll(left);
    if (one.key === at) go(left.at(-1)!.key);
  };
  const handle = () => (now ? handles.current.get(now.key)?.current : null);
  const add: Action<Entry> = { id: 'terminal.new', label: 'New terminal', icon: Plus, does: another };
  const find: Action<Entry> = { id: 'terminal.find', label: 'Find', icon: Search, does: () => handle()?.find() };
  const acts: Acts<Entry> = [
    add, find,
    { id: 'terminal.text', label: 'Choose text', icon: TextSelect, does: () => handle()?.text() },
    { id: 'terminal.paste', label: 'Paste', icon: ClipboardPaste, does: () => handle()?.paste() },
    { id: 'terminal.end', label: 'End this terminal', icon: Square, does: () => { if (now) close(now); } },
  ];
  return (
    <NodeScreen
      node={node} room="full" back={{ to: address(node), name: node.name }} acts={acts} people={!phone} panel={null}
      tools={phone ? <Act quiet do={add} on={node} /> : <><Act quiet do={find} on={node} /><Act quiet do={add} on={node} /></>}
    >
      {!phone && <Sides node={node} at="terminal" />}
      {all.length > 1 && <Which all={all} at={now?.key ?? 0} onGo={go} />}
      <Canvas tall label="Terminal" reason="xterm.js draws the letters of a terminal, and takes the keys.">
        {all.filter((one) => seen.has(one.key)).map((one) => (
          <TerminalView key={one.key} session={one.session} shown={one === now} label={`${one.name} on ${node.name}`} handle={handleOf(one.key)} />
        ))}
      </Canvas>
    </NodeScreen>
  );
}

/** Which of them is in sight, by what each calls itself. */
function Which({ all, at, onGo }: { all: readonly One[]; at: number; onGo: (key: number) => void }) {
  const titles = useSyncExternalStore(
    (tell) => { const stops = all.map((one) => one.session.subscribe(tell)); return () => { for (const stop of stops) stop(); }; },
    () => all.map((one) => one.session.title || one.name).join('\n'),
  ).split('\n');
  const named = all.map((one, i) => ({ id: String(one.key), name: titles[i] ?? one.name }));
  // More than a few do not fit beside each other, and can be moved sideways.
  if (all.length > 3) return <Tabs label="Terminal" at={String(at)} onGo={(key) => onGo(Number(key))} tabs={named} />;
  return <OneOf label="Terminal" value={String(at)} onPick={(key) => onGo(Number(key))} options={named} />;
}

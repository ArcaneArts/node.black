// The screen of a computer, to look at and to use.

import { NodeScreen, useAddress } from '@node-black/app';
import { type Entry, useClient } from '@node-black/client';
import { isDirect, type ScreenHandle, ScreenView, Session, setDirect } from '@node-black/screen';
import { Act, type Action, type Acts, Canvas, Nothing, OneOf, Tabs, useWidth } from '@node-black/ui';
import { Expand, Keyboard, Monitor, MousePointerClick, ScanSearch } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { Sides } from './computer.tsx';

export function ScreenSide({ node }: { node: Entry }) {
  const { wire } = useClient();
  const writes = node.level === 'write' || node.level === 'admin';
  if (!writes) return <Frame node={node}><Nothing title="The screen needs Write here" /></Frame>;
  if (!wire.program) return <Frame node={node}><Nothing title="A screen needs a real server" icon={Monitor} /></Frame>;
  return <Shown node={node} />;
}

function Frame({ node, children }: { node: Entry; children: ReactNode }) {
  const address = useAddress();
  const phone = useWidth() === 'phone';
  return <NodeScreen node={node} back={{ to: address(node), name: node.name }}>{!phone && <Sides node={node} at="screen" />}{children}</NodeScreen>;
}

function Shown({ node }: { node: Entry }) {
  const { wire } = useClient();
  const address = useAddress();
  const phone = useWidth() === 'phone';
  const session = useMemo(() => new Session((ask, hears) => {
    if (!wire.program) throw new Error('There is no way to a computer here');
    return wire.program({ ref: node.ref, what: 'desktop', ask }, hears);
  }), [wire, node.ref]);
  useEffect(() => () => session.leave(), [session]);
  const handle = useRef<ScreenHandle>(null);
  const about = useSyncExternalStore(session.subscribe, () => session.about);
  const [actual, setActual] = useState(false);
  const [direct, setTaps] = useState(isDirect);
  const control = about?.control === true;
  const looks = () => (control ? undefined : 'This computer only lets you look');
  const keys = (id: string, label: string, pressed: readonly string[]): Action<Entry> => ({ id: `screen.${id}`, label, icon: Keyboard, not: looks, does: () => handle.current?.press(pressed) });
  const size: Action<Entry> = { id: 'screen.size', label: 'Actual size', icon: ScanSearch, on: () => actual, does: () => { handle.current?.actual(!actual); setActual(!actual); } };
  const type: Action<Entry> = { id: 'screen.type', label: 'Keyboard', icon: Keyboard, not: looks, does: () => handle.current?.keyboard() };
  const full: Action<Entry> = { id: 'screen.full', label: 'Whole window', icon: Expand, does: () => handle.current?.full() };
  const acts: Acts<Entry> = [
    size, ...(phone ? [] : [full]),
    // A finger is wide, and what is on a screen is small. So it moves the pointer.
    ...(phone ? [{ id: 'screen.direct', label: 'Tap where the finger is', icon: MousePointerClick, not: looks, on: () => direct, does: () => { setDirect(!direct); setTaps(!direct); } } satisfies Action<Entry>] : []),
    '-',
    // The browser, or the system here, keeps these for itself.
    keys('switch', 'Press Alt and Tab', ['Alt', 'Tab']),
    keys('meta', about?.system === 'macos' ? 'Press Command and Space' : 'Press the Windows key', about?.system === 'macos' ? ['Meta', ' '] : ['Meta']),
    keys('lock', 'Press Control, Alt and Delete', ['Control', 'Alt', 'Delete']),
  ];
  const monitors = about?.monitors ?? [];
  const named = monitors.map((one, i) => ({ id: String(i), name: one.name }));
  const choose = (id: string) => session.choose(Number(id));
  return (
    <NodeScreen
      node={node} room="full" back={{ to: address(node), name: node.name }} acts={acts} people={!phone} panel={null}
      tools={phone ? (control ? <Act quiet do={type} on={node} /> : undefined) : <><Act quiet do={size} on={node} /><Act quiet do={full} on={node} /></>}
    >
      {!phone && <Sides node={node} at="screen" />}
      {monitors.length > 3 ? <Tabs label="Which screen" at={String(about?.monitor)} onGo={choose} tabs={named} />
        : monitors.length > 1 && <OneOf label="Which screen" value={String(about?.monitor)} onPick={choose} options={named} />}
      <Canvas tall label="Screen" reason="The screen of a computer is drawn dot by dot, and takes the mouse and the keys.">
        <ScreenView session={session} label={`The screen of ${node.name}`} handle={handle} />
      </Canvas>
    </NodeScreen>
  );
}

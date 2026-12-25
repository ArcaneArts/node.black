// What is in a file from another service, what becomes of it, how far that is,
// and what was left out.

import { go, NodeScreen, pickFolder, useAddress, useKinds, useMe, useRoute } from '@node-black/app';
import { type Entry, type Import, useAsk, useClient, useNode } from '@node-black/client';
import { Act, ActRow, Checklist, Headline, List, Loading, Mark, Nothing, type Row, say, Section, Status, Strip, Switch, Text } from '@node-black/ui';
import { Folder, FolderInput, PackageOpen, PackageX, Play, RotateCcw, Square } from 'lucide-react';
import { useState } from 'react';
import { type Going, useImport } from './use-import.ts';
import { chosen, howFar, listed, number } from './words.ts';

export default function BringPage({ node }: { node: Entry }) {
  const going = useImport(node.ref);
  const { it, wrong } = going;
  return (
    <NodeScreen node={node} room="reading" panel={null} strip={wrong && <Strip tone="trouble" title="This did not work.">{wrong}</Strip>}>
      {!it ? (wrong ? <Nothing title="We cannot look into this file" icon={PackageX} /> : <Loading as="page" />)
        : it.state === 'reading' ? <Reading />
        : it.state === 'failed' ? <Nothing title="We cannot bring this in" icon={PackageX} act={{ label: 'Try again', does: going.again }}>{it.why}</Nothing>
        : it.state === 'ready' ? <Ready node={node} it={it} going={going} />
        : <Under it={it} going={going} />}
    </NodeScreen>
  );
}

function Reading() {
  return (
    <>
      <Headline>Looking into the file</Headline>
      <Status live={{ tone: 'moving', text: 'Counting what is in it' }} />
      <Text quiet>Nothing is made yet. You can go somewhere else meanwhile and come back.</Text>
    </>
  );
}

/** What does not come along, or not as it was. */
function Left({ it }: { it: Import }) {
  if (it.left.length === 0) return null;
  const rows = it.left.map((one): Row => ({ id: one.what, name: `${one.count === null ? '' : `${number(one.count)} `}${one.what}`, note: one.why }));
  return <Section title="What does not come along"><List label="What does not come along" rows={rows} few={8} /></Section>;
}

function Ready({ node, it, going }: { node: Entry; it: Import; going: Going }) {
  const client = useClient();
  const me = useMe();
  const { leadOf } = useKinds();
  const { query } = useRoute();
  const [without, setWithout] = useState<ReadonlySet<string>>(new Set());
  const [closed, setClosed] = useState(false);
  const [to, setTo] = useState<string | null>(query.get('to') ?? node.above.at(-1)?.ref ?? null);
  const [busy, setBusy] = useState(false);
  const { data: folder } = useNode(to);
  const { data: access } = useAsk('get_access', { ref: node.ref });

  const open = it.parts.filter((one) => !one.closed);
  const shut = it.parts.filter((one) => one.closed);
  const some = chosen(it.parts, without, closed);
  const holds = (part: Import['parts'][number]) => part.holds.filter((one) => one.count > 0).map((one) => `${number(one.count)} ${one.what}`).join(', ');
  const others = (access?.users ?? []).filter((one) => one.user.id !== client.me).length;
  const cannot = folder?.level === 'read' || folder?.level === null ? 'You cannot add things there' : some.length === 0 ? 'Nothing is ticked' : busy ? 'It is starting' : to === null ? 'Choose a folder first' : undefined;

  const start = async () => {
    setBusy(true);
    await going.run({ ...(to !== null && { to }), without: [...without], closed });
    setBusy(false);
  };
  const choose = () => pickFolder({ client, node: null, leadOf, top: to ?? me?.top.ref, title: 'Where to?', does: 'Put it here', onPick: (one) => setTo(one.ref) });
  return (
    <>
      <Headline><Mark>{it.service}</Mark> gave you {listed(it.holds)}.</Headline>
      {shut.length > 0 && others > 0 && (
        <Strip tone="attention" title="This file has closed conversations in it.">{others === 1 ? 'Somebody else' : `${others} other people`} can open it where it is now.</Strip>
      )}
      {it.parts.length > 1 ? (
        <Section title="What comes along">
          <Checklist label="What comes along" items={open.map((one) => ({ id: one.id, name: `${one.name}, ${holds(one)}`, done: !without.has(one.id) }))} onTick={(one, done) => setWithout((now) => { const next = new Set(now); if (done) next.delete(one.id); else next.add(one.id); return next; })} />
          {shut.length > 0 && <Switch name={shut.length === 1 ? 'One closed conversation as well' : `${number(shut.length)} closed conversations as well`} note={`${shut.slice(0, 3).map((one) => one.name).join('; ')}${shut.length > 3 ? ' and more' : ''}. They go into a folder that only you can open.`} on={closed} onSwitch={setClosed} />}
        </Section>
      ) : it.parts.map((one) => <Section key={one.id} title="What comes along"><List label="What comes along" rows={[{ id: one.id, name: one.name, note: holds(one) }]} /></Section>)}
      <Section title="Where it goes">
        <List label="Where it goes" rows={[{ id: 'to', name: folder?.name ?? (to === null ? 'Nowhere yet' : 'Loading'), note: it.parts.length > 1 ? `As a new folder, ${it.name}` : `As ${it.name}`, icon: Folder, end: <Act plain do={{ label: 'Change', icon: FolderInput, does: choose }} /> }]} />
      </Section>
      <ActRow><Act main do={{ label: 'Bring it in', icon: PackageOpen, not: () => cannot, does: () => void start() }} /></ActRow>
      <Text quiet>Everything carries the name it had there, and says that you brought it in. Nobody is told. You can take all of it back in one step.</Text>
      <Left it={it} />
    </>
  );
}

/** While it is made, and after that. */
function Under({ it, going }: { it: Import; going: Going }) {
  const client = useClient();
  const address = useAddress();
  const { leadOf } = useKinds();
  const [first] = it.made;
  const { data: top } = useNode(first?.ref ?? null);
  const gone = top?.trashed != null;
  const undo = () => {
    const all = it.made.map((one) => client.do('trash', { ref: one.ref }));
    say(`${it.name} is in the trash`, () => { for (const one of all) one.undo(); });
  };
  const made = it.made.map((one): Row => ({ id: one.ref, name: one.name, ...(top && one.ref === top.ref ? leadOf(top) : { icon: Folder }), to: address({ ...one, above: top?.ref === one.ref ? top.above : [], kind: top?.ref === one.ref ? top.kind : 'folder' }) }));
  const back = { label: 'Take it back', icon: RotateCcw, not: () => (gone ? 'It is in the trash' : it.state === 'running' ? 'Stop it first' : undefined), does: undo };
  return (
    <>
      {it.state === 'running' && <><Headline>Bringing in <Mark>{it.name}</Mark></Headline><Status live={{ tone: 'moving', text: howFar(it) }} /><Text quiet>It goes on when you leave this page.</Text></>}
      {it.state === 'stopped' && <><Headline>Stopped at <Mark>{howFar(it)}</Mark></Headline><Text>{it.why ?? 'You stopped it.'} What is here stays, and going on makes nothing twice.</Text></>}
      {it.state === 'done' && <Headline>{gone ? <>You took <Mark>{it.name}</Mark> back.</> : <><Mark>{it.name}</Mark> is here.</>}</Headline>}
      <ActRow>
        {it.state === 'running' && <Act main do={{ label: 'Stop', icon: Square, does: () => void going.stop() }} />}
        {it.state === 'stopped' && <Act main do={{ label: 'Go on', icon: Play, not: () => (gone ? 'It is in the trash' : undefined), does: () => void going.run({}) }} />}
        {it.state === 'done' && first && !gone && <Act main do={{ label: 'Open it', icon: Folder, does: () => { if (top) go(address(top)); } }} />}
        {it.state !== 'running' && it.made.length > 0 && <Act do={back} />}
        {it.state === 'done' && <Act do={{ label: 'Bring it in again', icon: PackageOpen, does: going.again }} />}
      </ActRow>
      {made.length > 0 && !gone && <Section title="What was made"><List label="What was made" rows={made} /></Section>}
      {it.state === 'done' && <Section title="What is in it"><List label="What is in it" few={12} rows={it.parts.filter((one) => one.on).map((one) => ({ id: one.id, name: one.name, note: `${number(one.done)} done` }))} /></Section>}
      <Left it={it} />
    </>
  );
}

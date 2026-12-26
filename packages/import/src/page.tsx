// What is in a file from another service, what becomes of it, how far that is,
// and what was left out.

import { go, NodeScreen, pickFolder, toRef, useAddress, useKinds, useMe, useRoute } from '@node-black/app';
import { type Entry, type Import, type ImportPart, useAsk, useClient, useNode } from '@node-black/client';
import { Act, ActRow, Headline, List, Loading, Mark, Nothing, type Row, say, Section, Status, Strip, Strong, Switch, Text } from '@node-black/ui';
import { Folder, FolderInput, PackageOpen, PackageX, Play, RotateCcw, Square } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { type Going, useImport } from './use-import.ts';
import { capital, chosen, howFar, listed, number } from './words.ts';

export default function BringPage({ node }: { node: Entry }) {
  const going = useImport(node.ref);
  const { it, wrong } = going;
  const strip = wrong && <Strip tone="trouble" title="This did not work.">{wrong}</Strip>;
  if (it?.state === 'ready') return <Ready node={node} it={it} going={going} strip={strip} />;
  return (
    <NodeScreen node={node} room="reading" panel={null} strip={strip}>
      {!it ? (wrong ? <Nothing title="We cannot look into this file" icon={PackageX} /> : <Loading as="page" />)
        : it.state === 'reading' ? <Reading />
        : it.state === 'failed' ? <Nothing title="We cannot bring this in" icon={PackageX} act={{ label: 'Try again', does: going.again }}>{it.why}</Nothing>
        : <Under it={it} going={going} />}
    </NodeScreen>
  );
}

/** What is in one part: `8 messages`. */
const holds = (part: ImportPart) => part.holds.filter((one) => one.count > 0).map((one) => `${number(one.count)} ${one.what}`).join(', ') || 'Nothing yet';

function Reading() {
  return (
    <>
      <Headline>Looking into the file</Headline>
      <Status live={{ tone: 'moving', text: 'Counting what is in it' }} />
      <Text quiet>Nothing is made yet. You can go somewhere else meanwhile and come back.</Text>
    </>
  );
}

/** What does not come along, or not as it was. Each with its reason in full,
 * because that is what somebody has to know before they start. */
function Left({ it }: { it: Import }) {
  if (it.left.length === 0) return null;
  return (
    <Section title="What does not come along">
      {it.left.map((one) => <Text key={one.what}><Strong>{one.count === null ? capital(one.what) : `${number(one.count)} ${one.what}`}.</Strong> {one.why}</Text>)}
    </Section>
  );
}

function Ready({ node, it, going, strip }: { node: Entry; it: Import; going: Going; strip: ReactNode }) {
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
  const others = (access?.users ?? []).filter((one) => one.user.id !== client.me).length;
  const cannot = folder?.level === 'read' || folder?.level === null ? 'You cannot add things there' : some.length === 0 ? 'Nothing is ticked' : busy ? 'It is starting' : to === null ? 'Choose a folder first' : undefined;

  const start = async () => {
    setBusy(true);
    await going.run({ ...(to !== null && { to }), without: [...without], closed });
    setBusy(false);
  };
  const choose = () => pickFolder({ client, node: null, leadOf, top: to ?? me?.top.ref, title: 'Where to?', does: 'Put it here', onPick: (one) => setTo(one.ref) });
  const turn = (id: string) => setWithout((now) => {
    const next = new Set(now);
    if (!next.delete(id)) next.add(id);
    return next;
  });
  const rows = open.map((one): Row => ({
    id: one.id, name: one.name, note: without.has(one.id) ? 'Stays out' : holds(one), dim: without.has(one.id),
    ...(it.parts.length > 1 && { end: <Act plain do={{ label: without.has(one.id) ? 'Take it along' : 'Leave out', does: () => turn(one.id) }} /> }),
  }));
  return (
    <NodeScreen node={node} room="reading" panel={null} strip={strip} main={<Act main do={{ label: 'Bring it in', icon: PackageOpen, not: () => cannot, does: () => void start() }} />}>
      <Headline><Mark>{it.service}</Mark> gave you {listed(it.holds)}.</Headline>
      <Text quiet>{it.service === 'Slack' ? 'Each message keeps its date and the name it had there, and says that you brought it in.' : 'It is made by you, and its history says so.'} Nobody is told. You can take all of it back in one step.</Text>
      {shut.length > 0 && others > 0 && (
        <Strip tone="attention" title="This file has closed conversations in it.">{others === 1 ? 'Somebody else' : `${others} other people`} can open it where it is now.</Strip>
      )}
      {it.with.length > 0 && <Text quiet>{number(it.with.length + 1)} files belong together: {[it.file, ...it.with].map((one) => one.name).sort().join(', ')}.</Text>}
      <Section title="Where it goes">
        <List label="Where it goes" rows={[{ id: 'to', name: folder?.name ?? (to === null ? 'Nowhere yet' : 'Loading'), note: it.service === 'Trello' ? `As a table, ${it.name}` : `As a new folder, ${it.name}`, icon: Folder, end: <Act plain do={{ label: 'Change', icon: FolderInput, does: choose }} /> }]} />
      </Section>
      {shut.length > 0 && (
        <Section title="Only for you">
          <Switch name={shut.length === 1 ? 'The closed conversation as well' : `The ${number(shut.length)} closed conversations as well`} note={`${shut.slice(0, 3).map((one) => one.name).join('; ')}${shut.length > 3 ? ' and more' : ''}. They go into a folder that nobody else can open.`} on={closed} onSwitch={setClosed} />
        </Section>
      )}
      {rows.length > 0 && <Section title="What comes along"><List label="What comes along" rows={rows} few={12} /></Section>}
      <Left it={it} />
    </NodeScreen>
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
      {it.state === 'done' && <Section title="What is in it"><List label="What is in it" few={12} rows={it.parts.filter((one) => one.on).map((one) => ({ id: one.id, name: one.name, note: holds(one), ...(one.made && !gone && { to: toRef(one.made) }) }))} /></Section>}
      <Left it={it} />
    </>
  );
}

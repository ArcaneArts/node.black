// What hangs on a message: files, pictures, and a card for everything it leads
// to. A card is alive: it says what is going on with that thing right now.

import { download, quickNode, toRef, useAddress, useKinds, useLinks } from '@node-black/app';
import { type Entry, isRef, refInto, refToRecord, useAskAll, useClient } from '@node-black/client';
import { List, type Row, largeShot, type Shot, Shots, size } from '@node-black/ui';
import { File } from 'lucide-react';
import { useMemo } from 'react';
import type { Attached, Said } from './model.ts';
import { linkedIn } from './model.ts';
import type { Coming } from './outbox.ts';

export function Carried({ node, said }: { node: Entry; said: Pick<Said, 'id' | 'text' | 'files' | 'attached'> }) {
  const client = useClient();
  const { leadOf, coverOf, nameOf, nowOf } = useKinds();
  const address = useAddress();
  // In an app for a phone the page has another address than the server.
  const home = useLinks().to('/').replace(/\/$/, '');
  const links = useMemo(() => linkedIn(said.text, home).filter((ref) => !said.files.includes(ref) && ref !== node.ref), [said.text, said.files, node.ref, home]);
  const refs = useMemo(() => [...said.files, ...links], [said.files, links]);
  const found = useAskAll('get', refs.map((ref) => ({ ref })));
  const open = found.map(({ data }) => (data && data.level !== null && data.kind !== 'user' ? data : undefined));
  const statuses = useAskAll('get_status', open.flatMap((one) => (one ? [{ ref: one.ref }] : [])));
  const shots: Shot[] = [];
  const rows: Row[] = [];
  refs.forEach((ref, i) => {
    const one = open[i];
    const isFile = i < said.files.length;
    if (!one) {
      // A file that came with it leaves its place, so nothing jumps. A link says
      // everything in the text already.
      if (isFile && !found[i]?.error) rows.push({ id: ref, name: 'A file', icon: File, dim: true });
      else if (isFile) rows.push({ id: ref, name: 'A file that is not here', icon: File, dim: true, note: 'It was removed, or it is in a folder you cannot open' });
      return;
    }
    const cover = isFile ? coverOf(one) : undefined;
    if (cover) return void shots.push({ id: ref, name: one.name, source: cover, to: address(one) });
    const status = statuses[open.slice(0, i).filter(Boolean).length]?.data;
    const live = nowOf(one, status);
    rows.push({ id: ref, name: one.name, ...leadOf(one), to: isRef(ref) ? toRef(ref) : address(one), note: one.bytes ? size(one.bytes) : nameOf(one), ...(live && { live }) });
  });
  const from = (one: Attached) => client.wire.address({ ref: refToRecord(node.ref, 'message', said.id), blob: one.blob });
  // The driver lists them as files, so there each has its name.
  const save = (one: Attached) => download(client.wire.address({ ref: refInto(node.ref, `files/${said.id}/${one.name}`) }, { download: true }), one.name);
  for (const one of said.attached) {
    // Only one that this browser could draw when it was sent has a size.
    if (one.width) shots.push({ id: one.blob, name: one.name, source: from(one), width: one.width, height: one.height, onSave: () => save(one) });
    else rows.push({ id: one.blob, name: one.name, icon: File, note: one.bytes === undefined ? undefined : size(one.bytes) });
  }
  if (shots.length + rows.length === 0) return null;
  /** One that is only in the message is a picture and nothing else. */
  const quick = (shot: Shot) => quickNode(open[refs.indexOf(shot.id)]) ?? largeShot(shot);
  return (
    <>
      {shots.length > 0 && <Shots label="Pictures" all={shots} quick={quick} />}
      {rows.some((one) => one.to || one.dim) && <List label="Things in this message" quick={({ id }) => quickNode(open[refs.indexOf(id)])} rows={rows.filter((one) => one.to || one.dim)} />}
      {rows.some((one) => !one.to && !one.dim) && <List label="Files in this message" rows={rows.filter((one) => !one.to && !one.dim)} onOpen={(row) => { const one = said.attached.find((each) => each.blob === row.id); if (one) save(one); }} />}
    </>
  );
}

/** Files that are still on their way. A picture is there from the start. */
export function OnTheirWay({ all }: { all: readonly Coming[] }) {
  const shots = all.flatMap((one, i): Shot[] => (one.source ? [{ id: String(i), name: one.name, source: one.source, width: one.width, height: one.height }] : []));
  const rows = all.flatMap((one, i): Row[] => (one.source ? [] : [{ id: String(i), name: one.name, icon: File, note: size(one.bytes) }]));
  return <>{shots.length > 0 && <Shots label="Pictures" all={shots} />}{rows.length > 0 && <List label="Files" rows={rows} />}</>;
}

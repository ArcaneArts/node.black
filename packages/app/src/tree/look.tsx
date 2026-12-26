// The chosen thing beside the list. Every kind has the same parts in the same
// order, and its driver fills the frame at the top.

import { type Entry, hasPath, pathOf, TOP, useAsk, useInside, useNode } from '@node-black/client';
import { Act, type Action, count, Largest, Look, type LookAt, type Part, size, Summary } from '@node-black/ui';
import { useNodeActs } from '../node-acts.tsx';
import { KeepHere, Lately, WhoHas } from '../node-screen.tsx';
import { Meanwhile } from '../later.tsx';
import { load, useKinds } from '../setup.tsx';
import { useTrouble } from './now.ts';
import { bytesOf } from './rows.ts';

/** What is in a folder: pictures if that is what it holds, or else what uses the
 * space. */
function useFolderLook(node: Entry): LookAt {
  // Nothing else is asked what is in it. A computer would have to look on its disk.
  const { items } = useInside(node.holds_nodes ? node.ref : null);
  const { coverOf } = useKinds();
  const covers = items.map(coverOf).filter((one) => one !== undefined);
  if (covers.length > 3 && covers.length > items.length * 0.8) return { as: 'pictures', pictures: covers };
  const parts = items.flatMap((one): Part[] => (one.level === null || !bytesOf(one) ? [] : [{ id: one.ref, name: one.name, size: bytesOf(one) ?? 0 }]));
  return parts.length > 0 ? { as: 'chart', chart: <Largest parts={parts} /> } : { as: 'nothing' };
}

export function NodeLook({ node: chosen, isPlace }: {
  node: Entry;
  /** Nothing is chosen, and this is the folder itself. */
  isPlace: boolean;
}) {
  // Of a link, people want to see what it leads to.
  const { data: there } = useNode(chosen.link);
  const node = there ?? chosen;
  const { nameOf, leadOf, web, nowOf } = useKinds();
  const acts = useNodeActs();
  const folder = useFolderLook(node);
  const { items, more } = useInside(node.holds_nodes ? node.ref : null);
  const status = useAsk('get_status', { ref: node.ref }).data;
  const trouble = useTrouble(items);
  const look = web(node.kind)?.look;
  const Own = look && load(look);
  const bytes = bytesOf(node);
  const kind = node.ref === TOP ? 'Organization' : nameOf(node);
  const things = node.holds_nodes ? (items.length === 0 ? 'empty' : `${count(items.length, 'thing')}${more ? ' or more' : ''}`) : undefined;
  const find = (id: string) => acts.find((one): one is Action<Entry> => one !== '-' && one.id === id);
  const [open, share] = [find('node.open'), find('node.share')];
  return (
    <Summary
      name={chosen.name} note={[chosen.link ? `Link to ${there ? kind.toLowerCase() : 'something you cannot open'}` : kind, things, bytes ? size(bytes) : undefined].filter(Boolean).join(', ')} {...(hasPath(node) && node.ref !== TOP && { path: pathOf(node) })} live={nowOf(node, status) ?? trouble}
      lead={leadOf(node)}
      look={Own ? <Meanwhile value={<Look of={{ as: 'nothing' }} lead={leadOf(node)} />}><Own node={node} /></Meanwhile> : node.holds_nodes ? folder : { as: 'nothing' }}
      acts={<>{!isPlace && open && <Act main do={open} on={node} />}{share && <Act do={share} on={node} />}</>}
    >
      <KeepHere node={node} />
      <WhoHas node={node} />
      <Lately node={node} most={3} />
    </Summary>
  );
}

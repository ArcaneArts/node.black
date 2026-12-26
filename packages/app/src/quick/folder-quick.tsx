// A quick look at whatever holds other things: how much is in it, the newest
// pictures, and the things themselves. To go on in there, people press one.

import { type Entry, useInside } from '@node-black/client';
import { count, List, Loading, Nothing, QuickPage, Section, type Shot, Shots, size, Text, useWords } from '@node-black/ui';
import { type ReactNode, useMemo } from 'react';
import { useAddress, useKinds } from '../setup.tsx';
import { useNow } from '../tree/now.ts';
import { bytesOf, changeOf, sorted } from '../tree/rows.ts';

/** So many pictures, and so many names before "Show all". */
const [PICTURES, FEW] = [8, 24];

export function FolderQuick({ node, above }: {
  node: Entry;
  /** What stands before it, for something that is more than a folder. */
  above?: ReactNode;
}) {
  const { items, more, loading, error } = useInside(node.ref);
  const { leadOf, kind, coverOf, shut } = useKinds();
  const { ago } = useWords();
  const address = useAddress();
  const now = useNow(items);
  const things = useMemo(() => sorted(items, { by: 'name', down: false }), [items]);
  const pictures = useMemo(() => items.flatMap((one): (Shot & { at: number })[] => {
    const source = coverOf(one);
    return source ? [{ id: one.ref, name: one.name, source, to: address(one), at: one.changed ?? 0 }] : [];
  }).toSorted((a, b) => b.at - a.at).slice(0, PICTURES), [items, coverOf, address]);
  if (error) return <QuickPage>{above}<Nothing title="It cannot be shown right now">{error.message}</Nothing></QuickPage>;
  if (loading) return <QuickPage>{above}<Loading /></QuickPage>;
  if (items.length === 0) return <QuickPage>{above}<Nothing title={`Nothing in ${node.name} yet`} /></QuickPage>;
  // Of each kind how many, the most first.
  const kinds = new Map<string, number>();
  for (const one of items) {
    const name = (kind(one.kind)?.name ?? one.kind).toLowerCase();
    if (!shut(one)) kinds.set(name, (kinds.get(name) ?? 0) + 1);
  }
  const parts = [...kinds].toSorted((a, b) => b[1] - a[1]).slice(0, 4).map(([name, many]) => count(many, name));
  const bytes = bytesOf(node);
  return (
    <QuickPage>
      {above}
      <Text quiet>{more ? `More than ${count(items.length, 'thing')}` : `${count(items.length, 'thing')}${kinds.size > 0 ? `: ${parts.join(', ')}${kinds.size > parts.length ? ' and more' : ''}` : ''}`}{bytes ? `. ${size(bytes)} in all.` : '.'}</Text>
      {pictures.length > 0 && <Section title={pictures.length > 1 ? 'Newest pictures' : 'Picture'} quiet><Shots label="Pictures" all={pictures} /></Section>}
      <Section title="What is in it" quiet>
        <List
          label={`In ${node.name}`} few={FEW}
          rows={things.map((one) => {
            const live = shut(one) ? { tone: 'quiet' as const, text: 'No access' } : now.get(one.ref);
            const bytes = one.level === null ? null : bytesOf(one);
            return { ...leadOf(one), id: one.ref, name: one.name, to: address(one), dim: shut(one), note: one.level === null ? undefined : [changeOf(one, ago), bytes ? size(bytes) : ''].filter(Boolean).join(' · '), ...(live && { live }) };
          })}
        />
        {more && <Text quiet small>And more. Open it to see all of them.</Text>}
      </Section>
    </QuickPage>
  );
}

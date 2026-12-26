// What somebody has not finished on their own computers. Only they see it.

import type { Entry } from '@node-black/client';
import { Ago, count, List, Section } from '@node-black/ui';
import { Laptop } from 'lucide-react';
import { useLook } from './data.ts';

interface Work { device: string; branch: string; at: number; files: string[]; total: number }

export function Unfinished({ node }: { node: Entry }) {
  const { data } = useLook<{ work: Work[] }>(node.ref, 'unfinished', {});
  if (!data || data.work.length === 0) return null;
  return (
    <Section title="Not finished, on your computers" quiet>
      <List
        label="Not finished" few={3}
        rows={data.work.map((one) => ({
          id: `${one.device}/${one.branch}`, name: one.device, aside: one.branch, icon: Laptop,
          note: `${count(one.total, 'file')}: ${one.files.slice(0, 3).join(', ')}${one.total > 3 ? ' and more' : ''}`, end: <Ago at={one.at} />,
        }))}
      />
    </Section>
  );
}

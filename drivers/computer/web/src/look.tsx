// A look at a computer, beside a list.

import { type Entry, useAsk, useRecords } from '@node-black/client';
import { Look, useWords } from '@node-black/ui';
import { aboutOf, cores, memory, systemOf, thereOf } from './words.ts';

export default function ComputerLook({ node }: { node: Entry }) {
  const words = useWords();
  const { records } = useRecords(node.ref, { kind: 'about', limit: 1 });
  const { data } = useAsk('programs', { ref: node.ref });
  const it = aboutOf(records[0]);
  const live = thereOf(data?.[0], words.ago);
  const known = it.system !== '';
  return (
    <Look of={{
      as: 'inside',
      inside: [
        { name: live?.text ?? 'Looking', note: known ? systemOf(it) : '' },
        ...(known ? [{ name: `${cores(it.cores)}, ${memory(it.memory)}`, note: [...it.tags, ...it.own].join(', ') }] : []),
      ],
    }} />
  );
}

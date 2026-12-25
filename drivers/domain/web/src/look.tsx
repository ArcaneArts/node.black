// A domain beside a list in the tree: its first records.

import { type Entry, useRecords } from '@node-black/client';
import { Look } from '@node-black/ui';
import { useMemo } from 'react';
import { inOrder, lineOf, shownValue, text, wholeName } from './model.ts';

export default function DomainLook({ node }: { node: Entry }) {
  const { records } = useRecords(node.ref, { kind: 'record', limit: 40 });
  const domain = text(useRecords(node.ref, { kind: 'domain', limit: 1 }).records[0], 'name') || node.name;
  const lines = useMemo(() => inOrder(records.map(lineOf)).slice(0, 6), [records]);
  if (lines.length === 0) return <Look of={{ as: 'nothing' }} />;
  return <Look of={{ as: 'inside', inside: lines.map((one) => ({ name: wholeName(one.name, domain), note: `${one.type} ${shownValue(one)}` })) }} />;
}

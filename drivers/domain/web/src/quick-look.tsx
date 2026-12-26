// How a domain is doing, and its records. Nobody outside is asked anything for it.

import type { KindQuick } from '@node-black/app';
import { useRecords } from '@node-black/client';
import { Facts, List, Loading, Nothing, QuickPage, Section, useWords } from '@node-black/ui';
import { useMemo } from 'react';
import { inOrder, lineOf, SAYS, seenOf, shownValue, text, wholeName } from './model.ts';

export default function DomainQuick({ node }: KindQuick) {
  const { ago } = useWords();
  const { records: [domain], loading } = useRecords(node.ref, { kind: 'domain', limit: 1 });
  const { records } = useRecords(node.ref, { kind: 'record', limit: 200 });
  const lines = useMemo(() => inOrder(records.map(lineOf)), [records]);
  if (loading && !domain) return <QuickPage><Loading /></QuickPage>;
  const name = text(domain, 'name') || node.name;
  const [seen, from] = [seenOf(domain), text(domain, 'from')];
  return (
    <QuickPage>
      <Facts facts={[{ name: 'Domain', value: name }, ...(from ? [{ name: 'Fetched from', value: from }] : seen ? [{ name: `Looked ${ago(seen.at)}`, value: SAYS[seen.state] }] : [])]} />
      <Section title="Records" quiet>
        {lines.length === 0 ? <Nothing title="No records yet" /> : <List label="Records" few={30} rows={lines.map((one) => ({ id: one.id, name: wholeName(one.name, name), aside: one.type, note: shownValue(one), dim: one.off }))} />}
      </Section>
    </QuickPage>
  );
}

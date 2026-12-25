// The people in a file with contacts. The server reads every version of the
// format, and gives plain cards.

import { type Entry, useAsk } from '@node-black/client';
import { Facts, List, Loading, Nothing, Prose, Section, Text } from '@node-black/ui';
import { type ReactNode, useMemo } from 'react';
import { cardOf, type Contact, type Fact } from './contact.ts';
import { whyNot } from './reading.tsx';

/** So many are shown in full, and of more only the names. */
const OPEN = 6;

const values = (facts: readonly Fact[]) => facts.map(({ name, value, link }) => ({ name, value: link ? <Prose text={link} /> : <Text>{value}</Text> }));

export function PeopleIn({ node, not }: { node: Entry; not: (why: string) => ReactNode }) {
  const { data, error } = useAsk('read', { ref: `${node.ref}/people.json` });
  const people = useMemo(() => {
    try {
      return data?.text ? (JSON.parse(data.text) as Contact[]).map(cardOf) : undefined;
    } catch {
      return undefined;
    }
  }, [data?.text]);
  if (error) return not(whyNot(error));
  if (!data) return <Loading />;
  if (!people) return not('It is too large to show here.');
  if (people.length === 0) return <Nothing title="Nobody in it">This file has no contacts.</Nothing>;
  if (people.length <= OPEN) return people.map((one, i) => <Section key={i} title={one.name}>{one.does && <Text quiet>{one.does}</Text>}<Facts facts={values(one.facts)} /></Section>);
  return (
    <List
      label="People" few={200} unfold={(row) => <Facts facts={values(row.facts)} />}
      rows={people.map((one, i) => ({ id: String(i), who: { name: one.name, address: one.facts.find((fact) => fact.link)?.value ?? '' }, name: one.name, note: one.does, facts: one.facts }))}
    />
  );
}

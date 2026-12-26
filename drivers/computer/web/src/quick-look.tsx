// How a computer is doing: whether it is there, what it is, who uses it right now and
// what ran there last.

import type { KindQuick } from '@node-black/app';
import { useAsk, useList, useRecords } from '@node-black/client';
import { Facts, List, Loading, QuickPage, Section, Status, Text, useWords } from '@node-black/ui';
import { JobList } from './jobs.tsx';
import { aboutOf, cores, GIVES, memory, processorOf, systemOf, thereOf } from './words.ts';

export default function ComputerQuick({ node }: KindQuick) {
  const words = useWords();
  const { records, loading } = useRecords(node.ref, { kind: 'about', limit: 1 });
  const { data: programs } = useAsk('programs', { ref: node.ref });
  const { items: jobs } = useList('jobs', { computer: node.ref, limit: 8 });
  if (loading || !programs) return <QuickPage><Loading /></QuickPage>;
  const it = aboutOf(records[0]);
  const program = programs[0];
  const live = thereOf(program, words.ago) ?? { tone: 'quiet' as const, text: 'Nothing joined yet' };
  const uses = program?.uses ?? [];
  const tags = [...it.tags, ...it.own];
  return (
    <QuickPage>
      <Status live={live} />
      {it.system !== '' && (
        <Section>
          <Facts facts={[
            { name: 'System', value: systemOf(it) }, { name: 'Processor', value: [processorOf(it), it.cores > 0 && cores(it.cores)].filter(Boolean).join(', ') }, ...(it.memory > 0 ? [{ name: 'Memory', value: memory(it.memory) }] : []),
            ...(tags.length > 0 ? [{ name: 'Tags', value: tags.join(', ') }] : []),
          ]} />
        </Section>
      )}
      {uses.length > 0 && <Section title="Right now" quiet><List label="Right now" rows={uses.map((one) => ({ id: one.id, name: one.who.user?.name ?? 'Somebody', note: `${GIVES.find(({ id }) => id === one.what)?.name ?? one.what}, since ${words.clock(one.at)}` }))} /></Section>}
      <Section title="Jobs" quiet>{jobs.length === 0 ? <Text quiet>Nothing has run here that you can see.</Text> : <JobList jobs={jobs} at={false} />}</Section>
    </QuickPage>
  );
}

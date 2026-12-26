// What a form asks, and who answered lately.

import { type KindQuick, useAddress } from '@node-black/app';
import { useAsk, useRecords } from '@node-black/client';
import { count, List, Loading, Nothing, QuickPage, Section, Text, useWords } from '@node-black/ui';
import { ClipboardCheck } from 'lucide-react';
import { gist, titleOf } from './answers.ts';
import { readQuestion } from './model.ts';

const NAMES = { text: 'Words', long_text: 'Longer text', number: 'A number', date: 'A day', time: 'A day and a time', yes_no: 'Yes or no', one_of: 'One of several', several_of: 'Several of these', files: 'Files', node: 'Something from here' } as const;
const LATELY = 8;

export default function FormQuick({ node }: KindQuick) {
  const address = useAddress();
  const words = useWords();
  const { records, loading } = useRecords(node.ref, { kind: 'question', sort: [{ field: 'pos' }], limit: 200 });
  const { records: answers } = useRecords(node.ref, { kind: 'answer', sort: [{ field: 'at', down: true }], limit: LATELY });
  const { data: tally } = useAsk('tally', { ref: node.ref, query: { kind: 'answer' } });
  if (loading) return <QuickPage><Loading /></QuickPage>;
  const questions = records.map(readQuestion);
  if (questions.length === 0) return <QuickPage><Nothing title="It asks nothing yet" /></QuickPage>;
  const all = tally?.[0]?.count ?? answers.length;
  return (
    <QuickPage room="reading">
      <Text quiet>{count(questions.length, 'question')}, {all === 0 ? 'no answers yet' : count(all, 'answer')}.</Text>
      {answers.length > 0 && <Section title="Latest answers" quiet><List label="Latest answers" rows={answers.map((one) => ({ id: one.id, name: titleOf(one), icon: ClipboardCheck, note: [words.ago(Number(one.fields.sent)), gist(one, words)].filter(Boolean).join(' · '), to: address(node, { at: { kind: 'record', type: 'answer', id: one.id } }) }))} /></Section>}
      <Section title="What it asks" quiet><List label="Questions" few={30} rows={questions.map((one, i) => ({ id: one.id, name: `${i + 1}. ${one.label}`, note: [one.options ? one.options.map((each) => each.name).join(', ') : NAMES[one.type], one.must && 'has to be answered'].filter(Boolean).join(', ') }))} /></Section>
    </QuickPage>
  );
}

// What an automation does, whether it is on, and how the last runs went.

import type { KindQuick } from '@node-black/app';
import { Headline, List, Loading, Mark, Nothing, QuickPage, type Row, Section, Status, Text, useWords } from '@node-black/ui';
import { allSteps } from './model.ts';
import { sayRun } from './runs.tsx';
import { sayInput, sayStart, sayStep } from './say.ts';
import { usePlan } from './use-plan.ts';

export default function AutomationQuick({ node }: KindQuick) {
  const { plan, names, runs, loading } = usePlan(node);
  const { ago, moment, clock } = useWords();
  if (loading) return <QuickPage><Loading as="page" /></QuickPage>;
  if (!plan) return <QuickPage><Nothing title="It does nothing yet">Its page is where somebody says what starts it.</Nothing></QuickPage>;
  const { on, behind } = plan;
  return (
    <QuickPage room="reading">
      <Headline>When <Mark>{sayStart(plan.start, names, moment, clock)}</Mark></Headline>
      <Section><Status live={on && behind && behind.closed.length > 0 ? { tone: 'trouble', text: 'It cannot reach one of its places any more' } : on ? { tone: 'moving', text: `On, and acts for ${names.person(behind?.user ?? '') ?? 'somebody'}` } : { tone: 'quiet', text: 'Off' }} /></Section>
      <Section title="Then" quiet>
        {plan.steps.length === 0 ? <Text quiet>No steps yet.</Text> : <List label="Steps" few={30} rows={allSteps(plan.steps).map((one): Row => ({ id: one.id, name: one.title || sayStep(one, names), note: [one.title ? sayStep(one, names) : '', sayInput(one, names)].filter(Boolean).join('. ') || undefined }))} />}
      </Section>
      <Section title="Last runs" quiet>
        {runs.length === 0 ? <Text quiet>It has not run yet.</Text> : <List label="Runs" rows={runs.slice(0, 5).map((one) => ({ ...sayRun(one), end: ago(Number(one.fields.at)) }))} />}
      </Section>
    </QuickPage>
  );
}

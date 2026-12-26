// Trying it on something real: what every step would do, and nothing is done.

import { type Client, type NodeRecord, Problem, refToRecord, useAsk } from '@node-black/client';
import { Act, Dialog, List, Loading, type Row, show, Strip, Text } from '@node-black/ui';
import { type ReactNode, useEffect, useState } from 'react';
import { allSteps, type Plan } from './model.ts';
import { type Names, sayStep } from './say.ts';

interface Tried { starts: boolean; steps: { step: string; would: Record<string, unknown>; wrong: string | null }[] }

const NAMED = ['title', 'subject', 'name', 'text'];
/** What to call a record in a list. */
export const nameOf = (record: NodeRecord): string => String(NAMED.map((id) => record.fields[id]).find((it) => typeof it === 'string' && it) ?? record.id).slice(0, 100);

export const openTry = (about: { client: Client; node: string; plan: Plan; names: Names }): void => { show((close) => <Try {...about} close={close} />); };

function Try({ client, node, plan, names, close }: { client: Client; node: string; plan: Plan; names: Names; close: () => void }): ReactNode {
  const { start } = plan;
  const picks = start.when === 'happens' && !!start.record;
  const [item, setItem] = useState<string | null>(null);
  const { data } = useAsk('query', picks ? { ref: start.at ?? '', query: { kind: start.record ?? '', limit: 200 } } : null);
  const [tried, setTried] = useState<Tried | string | null>(null);
  useEffect(() => {
    if (picks && !item) return;
    client.do('call', { ref: node, action: 'try', on: null, input: item ? { item } : {} }, { quiet: true }).done
      .then((it) => setTried(it.reply as Tried), (e: unknown) => setTried(e instanceof Problem ? e.message : 'That did not work'));
  }, [client, node, item, picks]);
  if (picks && !item) {
    // The last ones there are the ones people remember.
    const all = [...(data?.items ?? [])].reverse().slice(0, 50);
    return (
      <Dialog title="Try it with" onClose={close}>
        {!data ? <Loading /> : all.length === 0 ? <Text quiet>There is nothing there yet to try it with.</Text> : (
          <List label="Things to try it with" few={12} rows={all.map((one) => ({ id: one.id, name: nameOf(one) }))} onOpen={({ id }) => setItem(refToRecord(start.at ?? '', start.record ?? '', id))} />
        )}
      </Dialog>
    );
  }
  const steps = new Map(allSteps(plan.steps).map((one) => [one.id, one]));
  return (
    <Dialog title="What it would do" wide onClose={close} foot={picks && <Act do={{ label: 'Try something else', does: () => { setItem(null); setTried(null); } }} />}>
      {tried === null ? <Loading /> : typeof tried === 'string' ? <Strip tone="trouble" title={tried} /> : (
        <>
          <Text quiet>{tried.starts ? 'This is what would happen. Nothing was done.' : 'This would not start it, because of its conditions. If it did, this would happen.'}</Text>
          <List
            label="Steps" few={30}
            rows={tried.steps.map((one, i): Row => {
              const step = steps.get(one.step);
              return { id: String(i), name: step ? step.title || sayStep(step, names) : one.step, note: sayWould(one.would), ...(one.wrong && { live: { tone: 'trouble' as const, text: one.wrong } }) };
            })}
          />
        </>
      )}
    </Dialog>
  );
}

/** A text with links, as whoever reads it later sees it. What was not made yet has
 * no address, so its link says which step makes it. */
export const plainly = (text: string): string => text.replace(/\[\(([^\]]+)\)\]\(\(\1\)\)/g, '(a link to what “$1” makes)').replace(/\[([^\]]+)\]\((?:node|https?):[^)\s]*\)/g, '$1').replace(/^>\s?/gm, '').replace(/\s*\n\s*/g, ' ').trim();
const short = (text: string): string => { const said = plainly(text); return said.length > 120 ? `${said.slice(0, 119)}…` : said; };

/** The values a step would use, in a line. */
function sayWould(would: Record<string, unknown>): string {
  if (would.does === 'only_if') return would.goes_on ? 'It goes on' : 'It ends here';
  if (would.does === 'for_each') return would.times === 1 ? 'Once' : would.times === 0 ? 'Not at all, there are none' : `${would.times} times`;
  if (would.does === 'tell') return String(would.text);
  const input = (would.input ?? {}) as Record<string, unknown>;
  const inner = (would.does === 'call' ? input.input : input) as Record<string, unknown> | undefined;
  const shown = Object.entries(inner ?? {}).filter(([id, value]) => !['ref', 'in', 'rename'].includes(id) && value !== null && typeof value !== 'object');
  // What it is called comes first, and a long letter leaves room for the rest.
  const isName = ([id]: [string, unknown]) => id !== 'text' && NAMED.includes(id);
  return [...shown.filter(isName), ...shown.filter((one) => !isName(one))].map(([id, value]) => `${id.replaceAll('_', ' ')}: ${short(String(value))}`).join(' · ');
}

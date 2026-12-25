// What is known about buying it: where, until when, and what it costs.

import { type Entry, type NodeRecord, useClient } from '@node-black/client';
import { Act, ActRow, Dialog, Facts, type Field, Form, Headline, Mark, say, Section, show, Switch, Text, useClock, useWords, type Values } from '@node-black/ui';
import { ExternalLink, Pencil, RotateCw } from 'lucide-react';
import { useState } from 'react';
import { wrongIn } from './make.tsx';
import { costOf, text } from './model.ts';
import { whyNot } from './screen.tsx';

const FIELDS: Field[] = [
  { id: 'registrar', name: 'Bought at', holds: 'text' },
  { id: 'manage', name: 'Address of its page there', holds: 'text', example: 'https://registrar.example/domains' },
  { id: 'runs_out', name: 'Runs out on', holds: 'date' },
  { id: 'renews', name: 'Renews by itself', holds: 'bool', help: 'Then you hear of it 30 days before, because it costs something. Otherwise two months before, and more often as the day comes near.' },
  { id: 'cost', name: 'Costs', holds: 'number', example: '12.50' },
  { id: 'currency', name: 'Currency', holds: 'text', example: 'EUR' },
  { id: 'years', name: 'For how many years', holds: 'number', example: '1' },
  { id: 'contact', name: 'Mail address of whoever looks after it', holds: 'text', help: 'Everybody can read it in the domain.' },
  { id: 'note', name: 'Note', holds: 'text', long: true },
];
const DAY = 86_400_000;

export function Details({ node, domain }: { node: Entry; domain: NodeRecord | undefined }) {
  const client = useClient();
  const { fromDate, heading } = useWords();
  const { now } = useClock();
  const [asking, setAsking] = useState(false);
  const not = () => (node.level === 'read' ? 'Needs Write' : undefined);
  const change = () => show((close) => (
    <Dialog title="Details" stays onClose={close}>
      <Form
        fields={FIELDS} start={(domain?.fields ?? {}) as Values} does="Save" onCancel={close}
        onSave={async (values) => {
          const input = Object.fromEntries(FIELDS.map(({ id }) => [id, values[id] === '' || values[id] === undefined ? null : values[id]]));
          const it = client.do('call', { ref: node.ref, action: 'details', input }, { quiet: true });
          try { await it.done; } catch (e) { return wrongIn(e, FIELDS); }
          close();
          say('Saved', it.undo);
          return undefined;
        }}
      />
    </Dialog>
  ));
  const ask = async () => {
    setAsking(true);
    try {
      const { reply } = await client.do('call', { ref: node.ref, action: 'ask_registry', input: {} }, { quiet: true }).done;
      const day = fromDate((reply as { runs_out: string }).runs_out);
      say(day === null ? 'Saved' : `It runs out on ${heading(day)}`);
    } catch (e) {
      say(whyNot(e));
    } finally {
      setAsking(false);
    }
  };
  const day = text(domain, 'runs_out') ? fromDate(text(domain, 'runs_out')) : null;
  const left = day === null ? undefined : Math.ceil((day - now()) / DAY);
  const manage = text(domain, 'manage');
  const cost = costOf(domain);
  return (
    <>
      {day !== null && left !== undefined && (
        <Headline>{left < 0 ? 'It ran out on ' : domain?.fields.renews === true ? 'It renews on ' : 'It runs out on '}<Mark full={left <= 30}>{heading(day)}</Mark>{left >= 0 && left <= 400 ? `, in ${left === 1 ? 'one day' : `${left} days`}` : ''}.</Headline>
      )}
      <Section title="Where you bought it">
        {day === null && !text(domain, 'registrar') && !cost ? <Text quiet>Say where you bought it and until when you have it, and you hear of it in time.</Text> : (
          <Facts facts={[
            ...(text(domain, 'registrar') ? [{ name: 'Bought at', value: text(domain, 'registrar') }] : []),
            ...(cost ? [{ name: 'Costs', value: cost }] : []),
            { name: 'Renews by itself', value: domain?.fields.renews === true ? 'Yes' : 'No' },
            ...(text(domain, 'contact') ? [{ name: 'Looked after by', value: text(domain, 'contact') }] : []),
            ...(text(domain, 'note') ? [{ name: 'Note', value: text(domain, 'note') }] : []),
          ]} />
        )}
        <ActRow>
          <Act do={{ label: 'Change', icon: Pencil, not, does: change }} />
          {manage && <Act do={{ label: 'Open its page there', icon: ExternalLink, does: () => { window.open(manage, '_blank', 'noopener,noreferrer'); } }} />}
        </ActRow>
      </Section>
      <Section title="Ask the registry">
        <Text quiet>The registry of most endings says when a domain runs out. Asking tells it that somebody wants to know, so it only happens when you want that.</Text>
        <ActRow><Act do={{ label: asking ? 'Asking' : 'Ask now', icon: RotateCw, not: () => (asking ? 'Asking' : not()), does: () => { void ask(); } }} /></ActRow>
        <Switch name="Ask every week" on={domain?.fields.weekly === true} {...(not() && { not: not() })} onSwitch={(weekly) => { client.do('call', { ref: node.ref, action: 'details', input: { weekly } }); }} />
      </Section>
    </>
  );
}

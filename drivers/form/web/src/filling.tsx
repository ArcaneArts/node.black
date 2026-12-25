// A form while somebody fills it in, and what they read once it is sent.

import { useClient } from '@node-black/client';
import { Act, ActRow, Form, Headline, Nothing, Section, Strip, Text, useWords, type Values, Prose } from '@node-black/ui';
import { useMemo, useState } from 'react';
import { type Choosable, fieldsFor, type Filled, isFilled, send, valuesFrom } from './fill.ts';
import type { Answers, Question } from './model.ts';

export interface Asks {
  name: string;
  closed: boolean;
  /** Said while it is closed. */
  text?: string;
  intro?: string;
  questions?: readonly Question[];
}
/** What somebody sent a moment ago and may still change. */
export interface Earlier {
  answer: string;
  key?: string | undefined;
  values: Answers;
  until: number;
}

export function Filling({ node, form, earlier, titled = true, choosable, most, onSent }: {
  node: string;
  form: Asks;
  earlier?: Earlier | undefined;
  /** False where the name stands above already. */
  titled?: boolean;
  choosable?: Choosable;
  /** How large a file can be, in bytes. */
  most?: number;
  onSent?: (it: Filled | null, values: Values) => void;
}) {
  const client = useClient();
  const { clock } = useWords();
  const all = form.questions ?? [];
  const [values, setValues] = useState<Values>({});
  /** Going on with what was sent. */
  const [going, setGoing] = useState<Earlier | null>(null);
  const [sent, setSent] = useState<Filled | null>(null);
  /** Goes up for a fresh form. */
  const [round, setRound] = useState(0);
  const fields = useMemo(() => fieldsFor(all, values, choosable), [all, values, choosable]);
  const change = (from: Earlier) => {
    setValues(valuesFrom(all, from.values));
    setGoing(from);
    setSent(null);
    setRound((now) => now + 1);
  };
  const again = () => {
    setValues({});
    setGoing(null);
    setSent(null);
    setRound((now) => now + 1);
  };
  const last = earlier && earlier.until > Date.now() ? earlier : undefined;
  if (form.closed) return <Nothing title={titled ? form.name : 'This form is closed'}>{form.text || 'It takes no answers any more.'}</Nothing>;
  if (sent) {
    return (
      <>
        <Headline>{sent.thanks ? 'Sent' : 'Thank you'}</Headline>
        <Prose text={sent.thanks || 'It was sent.'} />
        <ActRow>{last && <Act do={{ label: 'Change it', does: () => change(last) }} />}<Act do={{ label: 'Fill in another', does: again }} /></ActRow>
        {last && <Text quiet small>It can be changed until {clock(last.until)}.</Text>}
      </>
    );
  }
  return (
    <>
      {titled && <Headline>{form.name}</Headline>}
      {form.intro && <Prose text={form.intro} />}
      {last && !going && <Strip tone="quiet" title="You sent this a moment ago." act={{ label: 'Change it', does: () => change(last) }}>It can be changed until {clock(last.until)}.</Strip>}
      {all.length === 0 ? <Text quiet>Nothing is asked here yet.</Text> : (
        <Section><Form
          key={round} fields={fields} start={values} does={going ? 'Send the change' : 'Send'} {...(going && { onCancel: again })} onChange={setValues}
          onSave={async (now) => {
            const got = await send(client, node, all, now, going ?? undefined, most);
            if (!isFilled(got)) return got;
            setSent(got);
            onSent?.({ ...got, ...(going?.key && { key: going.key }) }, now);
            return undefined;
          }}
        /></Section>
      )}
    </>
  );
}

// A `.env` file as its variables: names, with values that stay hidden until
// somebody wants to see one. It is an ordinary text file, and the page has a
// button that shows it as one.

import { type Entry, Problem, useAsk, useClient, useGoing } from '@node-black/client';
import { Act, ActRow, type Acts, count, type Cover, Covered, copySecret, Dialog, Find, Form, Loading, Nothing, say, show, Text } from '@node-black/ui';
import { Copy, Pencil, Plus, Trash2, Type } from 'lucide-react';
import { useMemo, useState } from 'react';
import { asFile, type Variable, variablesIn, withName, withNew, without, withValue, wrongName } from '@node-black/app';
import { whyNot } from './reading.tsx';
import type { Viewing } from './viewers.tsx';

/** One line on the page. An empty value has nothing to hide. */
interface Line extends Cover {
  it: Variable;
}
const lineOf = (it: Variable): Line => ({
  id: it.id, name: it.name, it, ...(it.value === '' ? { value: '' } : { get: () => it.value }),
  note: it.over ? 'Another one with this name follows, and that one counts' : undefined,
});

/** With more than this there is a field to find one. */
const MANY = 10;
/** Somebody else may write in it as well. */
const TRIES = 5;

export function EnvPage({ node, past, not }: Pick<Viewing, 'node' | 'past' | 'not'>) {
  const { data, error } = useAsk('read', { ref: node.ref, ...(past && { rev: past.rev }) });
  const [words, setWords] = useState('');
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const { change, why } = useChange(node, past !== undefined);
  const text = data?.text;
  const all = useMemo(() => (typeof text === 'string' ? variablesIn(text) : []), [text]);
  if (error) return not(whyNot(error));
  if (!data) return <Loading />;
  if (typeof text !== 'string') return not('This is not a text.');

  const seek = words.trim().toLowerCase();
  const shown = seek ? all.filter((one) => one.name.toLowerCase().includes(seek)) : all;
  const picked = shown.filter((one) => chosen.has(one.id));
  const some = picked.length > 0 ? picked : shown;
  const add = { label: 'Add a variable', icon: Plus, not: () => why, does: () => ask({ title: 'New variable', does: 'Add it', taken: (name) => all.some((one) => one.name === name), onSave: (name, value) => change((now) => withNew(now, name, value), `${name} added`) }) };
  const remove = (gone: readonly Variable[]) => {
    const ids = new Set(gone.map((one) => one.id));
    setChosen(new Set());
    void change((now) => without(now, ids), gone.length === 1 ? `${gone[0]?.name} removed` : `${count(gone.length, 'variable')} removed`).catch((e: unknown) => say(whyNot(e)));
  };
  const copyAll = () => void copySecret(() => asFile(some)).then((how) => say(how === 'copied' ? `${count(some.length, 'variable')} copied. The clipboard forgets them in a minute.` : 'This browser does not let us copy it.'));
  const acts: Acts<Line> = [
    { id: 'variable.change', label: 'Change', icon: Pencil, not: () => why, does: ({ it: one }) => ask({ title: one.name, does: 'Save', start: one, onSave: (name, value) => change((now) => withName(withValue(now, one.id, value), one.id, name), `${name} changed`) }) },
    { id: 'variable.name', label: 'Copy the name', icon: Type, does: (one) => { void navigator.clipboard?.writeText(one.name).then(() => say(`${one.name} copied`), () => say('This browser does not let us copy it.')); } }, '-',
    { id: 'variable.remove', label: 'Remove', icon: Trash2, not: () => why, does: ({ it }) => remove([it]) },
  ];
  if (all.length === 0) return <Nothing title="No variables yet" {...(why === undefined && { act: add })}>A variable is a name with a value that a program reads when it starts.</Nothing>;
  return (
    <>
      {all.length > MANY && <Find label="Find a variable" value={words} onFind={setWords}>{seek ? `${shown.length} found` : ''}</Find>}
      <ActRow>
        <Act do={add} />
        <Act do={{ label: picked.length > 0 ? `Copy ${picked.length}` : 'Copy all', icon: Copy, not: () => (some.length === 0 ? 'Nothing fits' : undefined), does: copyAll }} />
        {picked.length > 0 && <Act do={{ label: `Remove ${picked.length}`, icon: Trash2, not: () => why, does: () => remove(picked) }} />}
      </ActRow>
      {shown.length === 0 ? <Nothing title="Nothing fits" /> : (
        <Covered label="Variables" names acts={acts} chosen={chosen} onChoose={setChosen} rows={shown.map(lineOf)} />
      )}
    </>
  );
}

type Change = (text: string) => string;

/** Changes the file: always what is there at that moment, so nothing that
 * somebody else wrote is lost. */
function useChange(node: Entry, isPast: boolean): { change: (does: Change, said: string) => Promise<void>; why: string | undefined } {
  const client = useClient();
  const { online } = useGoing();
  const why = node.rev === null ? 'It is in an archive' : node.trashed ? 'It is in the trash' : node.level === 'read' ? 'Needs Write' : isPast ? 'This is an earlier version' : undefined;
  const change = async (does: Change, said: string) => {
    for (let tries = 1; ; tries++) {
      const now = await client.ask('read', { ref: node.ref });
      if (typeof now.text !== 'string') throw new Error('This is not a text any more');
      const text = does(now.text);
      if (text === now.text) return;
      const it = client.do('write', { ref: node.ref, text, ...(now.rev !== null && { base: now.rev }) }, { quiet: online });
      try {
        // Without a connection it waits on this device, and nobody waits for that.
        if (online) await it.done;
      } catch (e) {
        if (e instanceof Problem && e.wrong.error === 'conflict' && tries < TRIES) continue;
        throw e;
      }
      say(said, it.undo);
      return;
    }
  };
  return { change, why };
}

/** Asks for a name and a value. */
function ask({ title, does, start, taken, onSave }: { title: string; does: string; start?: Variable; taken?: (name: string) => boolean; onSave: (name: string, value: string) => Promise<void> }) {
  show((close) => (
    <Dialog title={title} stays onClose={close}>
      <Form
        start={{ name: start?.name ?? '', value: start?.value ?? '' }} does={does} onCancel={close}
        fields={[{ id: 'name', name: 'Name', holds: 'text', required: true, example: 'DATABASE_URL' }, { id: 'value', name: 'Value', holds: 'text', long: true }]}
        onSave={async (values): Promise<Record<string, string> | undefined> => {
          const name = String(values.name).trim();
          const wrong = wrongName(name) ?? (taken?.(name) ? 'It is there already. Change that one.' : undefined);
          if (wrong) return { name: wrong };
          try {
            await onSave(name, String(values.value ?? ''));
          } catch (e) {
            return { '': whyNot(e) };
          }
          close();
          return undefined;
        }}
      >
        <Text quiet small>Everything else in the file stays as it is.</Text>
      </Form>
    </Dialog>
  ));
}

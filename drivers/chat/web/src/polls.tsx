// Asking everybody something, and what they said.

import { type Client, type Entry, newId, useClient, useRecords } from '@node-black/client';
import { Dialog, type Field, Form, Poll, say, show, useWords } from '@node-black/ui';
import { useMemo } from 'react';
import * as doing from './doing.ts';
import { type Said, votesOf } from './model.ts';

export function PollIn({ node, said }: { node: Entry; said: Said }) {
  const client = useClient();
  const { moment } = useWords();
  const { records } = useRecords(node.ref, votesOf(said.id));
  const options = useMemo(() => said.options.map((name, i) => ({ id: String(i), name, who: records.filter((one) => (one.fields.picks as unknown[] | undefined)?.includes(i)).map((one) => String(one.fields.user)) })), [said.options, records]);
  const over = said.closed !== undefined || (said.until !== undefined && said.until <= client.now());
  const { until } = said;
  return (
    <Poll
      label={said.text} options={options} many={said.many}
      note={over ? 'and it is over' : until !== undefined ? `open until ${moment(until)}` : undefined}
      onPick={over || node.level === null ? undefined : (ids) => { doing.vote(client, node.ref, said, ids.map(Number)); }}
    />
  );
}

const MOST = 10;
/** The next line is there as soon as the one before has something in it. */
const LINES: readonly Field[] = Array.from({ length: MOST }, (_, i): Field => ({
  id: `option${i}`, name: `Answer ${i + 1}`, holds: 'text', required: i < 2, example: ['Friday', 'Saturday'][i],
  when: (values) => i < 2 || Boolean(values[`option${i - 1}`]) || Boolean(values[`option${i}`]),
}));

export function askPoll({ client, node, thread, start = '' }: { client: Client; node: Entry; thread?: string | undefined; start?: string }): void {
  show((close) => (
    <Dialog title="Ask everybody" stays onClose={close}>
      <Form
        does="Ask" onCancel={close} start={{ question: start }}
        fields={[{ id: 'question', name: 'Question', holds: 'text', required: true, example: 'When do we lift the boats?' }, ...LINES, { id: 'many', name: 'More than one answer', holds: 'bool' }, { id: 'until', name: 'Open until', holds: 'time', example: 'You close it' }]}
        onSave={async (values) => {
          const options = LINES.map(({ id }) => String(values[id] ?? '').trim()).filter(Boolean);
          const twice = options.findIndex((one, i) => options.indexOf(one) < i);
          if (twice >= 0) return { [`option${twice}`]: 'This is there already' };
          if (typeof values.until === 'number' && values.until <= client.now()) return { until: 'This is over already' };
          const it = client.do('call', { ref: node.ref, action: 'poll', on: null, input: { id: newId(), question: String(values.question).trim(), options, ...(values.many === true && { many: true }), ...(typeof values.until === 'number' && { until: values.until }), ...(thread && { thread }) } }, { waits: true, quiet: true });
          if (client.wire.online.get()) await it.done;
          else say('Everybody is asked when you are back online', it.undo);
          close();
          return undefined;
        }}
      />
    </Dialog>
  ));
}

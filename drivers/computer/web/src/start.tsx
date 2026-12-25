// Asking what to run, and starting it.

import type { Client, Entry, Input } from '@node-black/client';
import { go, toApp } from '@node-black/app';
import { Dialog, type Field, Form, say, show, type Values } from '@node-black/ui';
import { pairs, tagsIn } from './words.ts';

const text = (value: unknown): string => (typeof value === 'string' ? value : '');
const number = (value: unknown): number | null => (typeof value === 'number' ? value : null);
const more = (values: Values) => values.more === true;
const contained = (values: Values) => values.where !== 'computer';

function fieldsFor(computer: boolean): readonly Field[] {
  return [
    { id: 'run', name: 'What to run', holds: 'text', long: true, example: 'uname -a', help: 'It stops at the first line that fails.' },
    { id: 'where', name: 'Where', holds: { one_of: ['container', 'computer'] }, options: { container: { name: 'In a container', note: 'It sees nothing of the computer' }, computer: { name: 'On the computer itself', note: 'Only where its owner lets you' } } },
    { id: 'image', name: 'Image', holds: 'text', example: 'alpine:3', when: contained },
    ...(computer ? [] : [{ id: 'tags', name: 'Only on computers with', holds: 'text', example: 'linux, gpu' } satisfies Field]),
    { id: 'more', name: 'More to choose', holds: 'bool' },
    { id: 'title', name: 'Name', holds: 'text', when: more },
    { id: 'tries', name: 'How often to try', holds: 'number', unit: 'times', when: more },
    { id: 'cores', name: 'Cores it needs', holds: 'number', when: more },
    { id: 'limit', name: 'End it after', holds: 'number', unit: 'minutes', when: more },
    { id: 'env', name: 'Environment', holds: 'text', long: true, example: 'NAME=value', when: more },
    { id: 'secrets', name: 'Secrets', holds: 'text', long: true, example: 'TOKEN=value', help: 'Hidden in what it prints, and gone once it is over.', when: more },
    { id: 'keep', name: 'Files to keep', holds: 'text', example: 'dist, report.pdf', when: more },
  ];
}

/** Opens the question. `at` is what the job belongs to. */
export function askWhatToRun(client: Client, at: Pick<Entry, 'ref' | 'kind' | 'name' | 'holds_nodes'>): void {
  const computer = at.kind === 'computer';
  show((close) => (
    <Dialog title={computer ? `Run something on ${at.name}` : 'Run something'} stays onClose={close}>
      <Form
        does="Run it" onCancel={close}
        start={{ where: 'container', image: 'alpine:3', tries: 1, cores: 1, limit: 60 }}
        fields={fieldsFor(computer).filter((one) => one.id !== 'keep' || at.holds_nodes)}
        onSave={async (values): Promise<void | Readonly<Record<string, string>>> => {
          const image = contained(values) ? text(values.image).trim() : '';
          const run = text(values.run);
          if (contained(values) && !image) return { image: 'Which image?' };
          if (!run.trim() && !image) return { run: 'Write what to run' };
          const env = pairs(text(values.env));
          if ('wrong' in env) return { env: env.wrong };
          const secrets = pairs(text(values.secrets));
          if ('wrong' in secrets) return { secrets: secrets.wrong };
          const input: Input<'start_job'> = {
            ref: at.ref,
            ...(run.trim() && { run }), ...(image && { image }),
            ...(text(values.title).trim() && { title: text(values.title) }),
            tags: tagsIn(text(values.tags)), env: env.values, secrets: secrets.values,
            tries: number(values.tries) ?? 1, cores: number(values.cores) ?? 1, limit: Math.round((number(values.limit) ?? 60) * 60),
            keep: text(values.keep).split(',').map((one) => one.trim()).filter(Boolean),
          };
          try {
            const job = await client.wire.run('start_job', input);
            close();
            go(toApp('computers', `job/${job.id}`));
          } catch (e) {
            const wrong = (e as { wrong?: { error?: string; field?: string; why?: string } }).wrong;
            const known = fieldsFor(computer).some((one) => one.id === wrong?.field);
            if (wrong?.error === 'bad_input' && wrong.field && known) return { [wrong.field]: wrong.why ?? 'This does not work' };
            say(e instanceof Error ? e.message : 'That did not work');
          }
          return undefined;
        }}
      />
    </Dialog>
  ));
}

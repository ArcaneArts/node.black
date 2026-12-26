// Bringing in what another password manager wrote, and taking things out again.
// Both happen in the browser.

import { asFile } from '@node-black/app';
import { newId } from '@node-black/client';
import { copySecret, count, type Field, Form, say, show, Text } from '@node-black/ui';
import { useState } from 'react';
import { type As, type Brought, read, toBitwarden, toCsv } from './bring.ts';
import { type Entry, NAMES, type Sort, SORTS } from './entries.ts';
import { InVault } from './forms.tsx';
import { type Session, whyNot } from './session.ts';

/** `12 sign-ins, 3 notes` */
function inWords(entries: readonly Pick<Entry, 'sort'>[]): string {
  return SORTS.flatMap((sort: Sort) => {
    const many = entries.filter((one) => one.sort === sort).length;
    return many > 0 ? [`${many} ${(many === 1 ? NAMES[sort].one : NAMES[sort].many).toLowerCase()}`] : [];
  }).join(', ');
}

export const askBring = (session: Session): void => { show((close) => <Bring session={session} onClose={close} />); };

function Bring({ session, onClose }: { session: Session; onClose: () => void }) {
  const [got, setGot] = useState<{ name: string; it: Brought }>();
  const fields: Field[] = got ? [] : [{ id: 'file', name: 'File', holds: 'blob', required: true, help: 'CSV of 1Password, Bitwarden, Chrome, Firefox or Apple Passwords, JSON of Bitwarden, or a .env file' }];
  return (
    <InVault session={session} title="Bring in" stays onClose={onClose}>
      {() => (
        <Form
          key={got ? 'yes' : 'file'} fields={fields} does={got ? `Bring in ${got.it.entries.length}` : 'Look into it'} onCancel={onClose}
          onSave={async ({ file }) => {
            try {
              if (!got) {
                if (!(file instanceof File)) return { file: 'Choose a file' };
                const it = read(file.name, await file.text());
                if (it.entries.length === 0) return { file: 'There is nothing in this file' };
                setGot({ name: file.name, it });
                return undefined;
              }
              const { entries } = got.it;
              // If the rest goes wrong, trying again must not add these twice.
              const rest = (many: number) => { if (many < entries.length) setGot({ ...got, it: { ...got.it, entries: entries.slice(many) } }); };
              if (!(await session.add(entries, rest))) return undefined;
              onClose();
              say(`${inWords(got.it.entries)} added. ${got.name} still has all of it in the open, so remove it.`);
              return undefined;
            } catch (e) {
              return { [got ? '' : 'file']: whyNot(e) };
            }
          }}
        >
          {got && <Text>From {got.it.from}: {inWords(got.it.entries)}.</Text>}
          {got && got.it.left.length > 0 && <Text quiet>Left out: {got.it.left.map((one) => `${one.many} ${one.what}`).join(', ')}.</Text>}
          {!got && <Text quiet small>The file is read here in the browser, and is not kept.</Text>}
        </Form>
      )}
    </InVault>
  );
}

const WAYS: Readonly<Record<As, { name: string; note: string }>> = {
  env: { name: '.env', note: 'Only variables' },
  csv: { name: 'CSV', note: 'Most programs read it. Without passkeys' },
  bitwarden: { name: 'JSON of Bitwarden', note: 'Everything, with passkeys' },
};

function save(name: string, text: string): void {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([text], { type: 'application/octet-stream' }));
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}
export { save as saveFile };

/** Takes some of them out, or all. */
export function askExport(session: Session, name: string, only: readonly { id: string; sort: Sort }[], all: boolean): void {
  const variables = only.filter((one) => one.sort === 'variable').length;
  const ways = (Object.keys(WAYS) as As[]).filter((one) => one !== 'env' || variables > 0);
  show((close) => (
    <InVault session={session} title={all ? 'Export everything' : `Export ${only.length}`} onClose={close}>
      {() => (
        <Form
          fields={[{ id: 'as', name: 'As', holds: { one_of: ways }, required: true, options: WAYS }]} start={{ as: variables === only.length ? 'env' : 'csv' }} does="Save the file" onCancel={close}
          onSave={async ({ as }) => {
            try {
              const got = await session.exported(all ? null : only.map((one) => one.id));
              if (!got) return undefined;
              const some = as === 'env' ? got.filter((one) => one.sort === 'variable') : got;
              if (as === 'env') save(`${name}.env`, asFile(some.map((one) => ({ name: one.title, value: one.value ?? '' }))));
              else if (as === 'csv') save(`${name}.csv`, toCsv(some));
              else save(`${name}.json`, toBitwarden(some, newId));
              close();
              say(`${inWords(some)} saved. Whoever has the file can read them.`);
              return undefined;
            } catch (e) {
              return { '': whyNot(e) };
            }
          }}
        />
      )}
    </InVault>
  ));
}

/** Variables as the lines of a `.env`, in the clipboard. */
export async function copyVariables(session: Session, ids: readonly string[]): Promise<void> {
  const how = await copySecret(async () => { const got = await session.exported(ids); return got && asFile(got.map((one) => ({ name: one.title, value: one.value ?? '' }))); });
  if (how !== 'left') say(how === 'copied' ? `${count(ids.length, 'variable')} copied. The clipboard forgets them in a minute.` : 'This browser does not let us copy it.');
}

// Conditions: each as a sentence, and a small form for one more.

import { Act, Dialog, Form, List, PickOne, show, Text } from '@node-black/ui';
import { Plus, Trash2 } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import type { Cond } from './model.ts';
import { IS, sayCond } from './say.ts';
import type { Put } from './values.ts';

const FREE = new Set(['empty', 'filled']);
/** Without what is only for texts, such as a link or a day in words. */
const bare = (text: string): string => text.replace(/\|\w+(?=\})/, '');

/** Asks for one condition. */
function askCond(puts: readonly Put[], onAdd: (cond: Cond) => void): void {
  const known = puts.filter((one) => !one.text.includes('|link'));
  show((close) => <OneMore puts={known} onAdd={onAdd} close={close} />);
}

function OneMore({ puts, onAdd, close }: { puts: readonly Put[]; onAdd: (cond: Cond) => void; close: () => void }): ReactNode {
  const [what, setWhat] = useState<string | null>(null);
  return (
    <Dialog title="Only if" stays onClose={close}>
      <PickOne label="What to look at" value={what} onPick={setWhat} options={puts.map((one) => ({ id: one.text, name: one.name }))} />
      <Form
        does="Add" onCancel={close}
        fields={[
          { id: 'is', name: 'How', holds: { one_of: Object.keys(IS) }, required: true, options: Object.fromEntries(Object.entries(IS).map(([id, name]) => [id, { name }])) },
          { id: 'value', name: 'What it should be', holds: 'text', when: (now) => !FREE.has(String(now.is)) },
        ]}
        onSave={({ is, value }): Readonly<Record<string, string>> | undefined => {
          if (!what) return { '': 'Say what to look at first' };
          if (!FREE.has(String(is)) && !value) return { value: 'Say what it should be' };
          onAdd({ what: bare(what), is: String(is), ...(!FREE.has(String(is)) && { value }) });
          close();
          return undefined;
        }}
      />
    </Dialog>
  );
}

/** The conditions of something, in a dialog of their own. */
export function openConds({ title, conds, puts, onSave }: { title: string; conds: readonly Cond[]; puts: readonly Put[]; onSave: (conds: Cond[]) => void }): void {
  show((close) => <Conds title={title} conds={conds} puts={puts} onSave={onSave} close={close} />);
}

function Conds({ title, conds, puts, onSave, close }: { title: string; conds: readonly Cond[]; puts: readonly Put[]; onSave: (conds: Cond[]) => void; close: () => void }): ReactNode {
  const [all, setAll] = useState<readonly Cond[]>(conds);
  return (
    <Dialog
      title={title} stays onClose={close}
      foot={<Act main do={{ label: 'Save', does: () => { onSave([...all]); close(); } }} />}
    >
      {all.length === 0 ? <Text quiet>No conditions. It always goes on.</Text> : (
        <List
          label="Conditions"
          rows={all.map((one, i) => ({ id: String(i), name: sayCond(one) }))}
          acts={[{ id: 'cond.remove', label: 'Remove', icon: Trash2, does: ({ id }) => setAll(all.filter((_, i) => String(i) !== id)) }]}
        />
      )}
      <Act do={{ label: 'Add a condition', icon: Plus, does: () => askCond(puts, (cond) => setAll((now) => [...now, cond])) }} />
    </Dialog>
  );
}

// The rules of a table: each as a sentence, with a switch, and a form for more.

import { nodeOf, refOf, useClient, useRecords } from '@node-black/client';
import { Act, type Acts, Dialog, Form, List, say, show, Switch, Text } from '@node-black/ui';
import { Pencil, Plus, Trash2 } from 'lucide-react';
import { forForm, isUndo } from './column-dialogs.tsx';
import { type Around, askRule, formOfRule, readRule, type Rule, ruleFrom, sayThen, sayWhen } from './rules.ts';

interface About extends Around { node: string; may: boolean }

export const openRules = (about: About): void => { show((close) => <Rules {...about} onClose={close} />); };

const RULES = { kind: 'rule', sort: [{ field: 'pos' }] };
function Rules({ node, may, onClose, ...around }: About & { onClose: () => void }) {
  const client = useClient();
  const { records } = useRecords(node, RULES);
  const rules = records.map(readRule);
  const run = (action: string, on: string, input: Record<string, unknown> = {}) => client.do('call', { ref: refOf(nodeOf(node)), action, on, input });
  const ask = (rule?: Rule) => {
    const start = rule ? formOfRule(rule, around) : { when: 'changed', does: 'tell' };
    if (!start) return void say('This rule does more than the form can ask for. Switch it off, or change it with the command line.');
    show((close) => (
      <Dialog title={rule ? 'Change the rule' : 'New rule'} stays onClose={close}>
        <Form
          fields={askRule(around)} start={start} does={rule ? 'Save' : 'Add the rule'} onCancel={close}
          onSave={async (values) => {
            const got = await forForm(client, node, rule ? 'change_rule' : 'add_rule', ruleFrom(values, around), askRule(around), rule?.id);
            if (!isUndo(got)) return got;
            close();
            return undefined;
          }}
        />
      </Dialog>
    ));
  };
  const not = () => (may ? undefined : 'Needs Write');
  const acts: Acts<{ id: string }> = [
    { id: 'rule.edit', label: 'Edit', icon: Pencil, not, does: ({ id }) => ask(rules.find((one) => one.id === id)) },
    '-',
    { id: 'rule.remove', label: 'Remove', icon: Trash2, not, does: ({ id }) => { say('The rule is removed', run('remove_rule', id).undo); } },
  ];
  return (
    <Dialog title="Rules" wide onClose={onClose} {...(may && { foot: <Act main do={{ label: 'Add a rule', icon: Plus, does: () => ask() }} /> })}>
      <Text quiet>What happens by itself. It is part of the same change, and undone with it.</Text>
      {rules.length === 0 ? <Text quiet>No rules yet.</Text> : (
        <List
          label="Rules" acts={acts}
          rows={rules.map((one) => ({
            id: one.id, name: sayWhen(one, around), note: sayThen(one, around), dim: !one.on, ...(one.trouble && { live: { tone: 'trouble' as const, text: one.trouble } }),
            end: <Switch name="On" on={one.on} onSwitch={(on) => { run('change_rule', one.id, { on }); }} {...(!may && { not: 'Needs Write' })} />,
          }))}
        />
      )}
    </Dialog>
  );
}

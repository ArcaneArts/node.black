// How an inbox is set up: its address, who writes from it, rules, folders, and
// what each person likes.

import { callAction, useKinds } from '@node-black/app';
import { type Entry, type NodeRecord, Problem, useAsk, useClient, useList, useRecords } from '@node-black/client';
import { Act, ActRow, count, Dialog, Facts, type Field, Form, Heading, List, OneOf, Screen, Section, say, show, Status, Text, useWords, type Values } from '@node-black/ui';
import { Mail, Pencil, Plus, Trash2 } from 'lucide-react';
import type { ReactNode } from 'react';
import { askAddress, askConnect } from './connect.tsx';
import { folderOf } from './model.ts';
import { isOurs } from './own.ts';

const text = (record: NodeRecord | undefined, field: string): string => (typeof record?.fields[field] === 'string' ? record.fields[field] : '');

export function MailSettings({ inboxes, back, strip }: { inboxes: readonly Entry[]; back: string; strip: ReactNode }) {
  return (
    <Screen title="Mail settings" room="reading" back={{ to: back, name: 'Mail' }} strip={strip}>
      {inboxes.map((one) => <InboxSettings key={one.ref} inbox={one} alone={inboxes.length === 1} />)}
      <ActRow><Act do={{ label: 'Make another inbox', icon: Plus, does: () => askAddress({}) }} /></ActRow>
    </Screen>
  );
}

function InboxSettings({ inbox, alone }: { inbox: Entry; alone: boolean }) {
  const client = useClient();
  const { kind } = useKinds();
  const { items: users } = useList('avatars', {});
  const { data: status } = useAsk('get_status', { ref: inbox.ref });
  const of = (type: string) => ({ kind: type, limit: 500 });
  const account = useRecords(inbox.ref, of('account')).records[0];
  const { records: identities } = useRecords(inbox.ref, of('identity'));
  const { records: rules } = useRecords(inbox.ref, { ...of('rule'), sort: [{ field: 'order' }] });
  const folders = useRecords(inbox.ref, of('folder')).records.map(folderOf).filter((one) => one.role === 'other');
  const choices = useRecords(inbox.ref, of('choices')).records[0];
  const { records: brought } = useRecords(inbox.ref, of('brought'));
  const { day } = useWords();
  const ours = identities.filter(isOurs);
  const [admin, can] = [inbox.level === 'admin', inbox.level !== 'read'];
  const manifest = kind(inbox.kind);
  const needsAdmin = () => (admin ? undefined : 'Needs Admin');
  const needsWrite = () => (can ? undefined : 'Needs Write');

  /** Uses an action, and shows what is wrong next to the field it is about. */
  const call = async (action: string, input: Record<string, unknown>, on: string | null, close: () => void, says: string): Promise<Record<string, string> | undefined> => {
    const given = Object.fromEntries(Object.entries(input).filter(([, value]) => value !== '' && value !== undefined));
    const it = client.do('call', { ref: inbox.ref, action, on, input: given }, { quiet: true });
    try {
      await it.done;
    } catch (e) {
      const field = e instanceof Problem && e.wrong.error === 'bad_input' ? e.wrong.field : '';
      return { [field]: e instanceof Problem && e.wrong.error === 'bad_input' ? e.wrong.why : e instanceof Error ? e.message : String(e) };
    }
    close();
    say(says, it.undo);
    return undefined;
  };
  const ask = (title: string, fields: Field[], start: Values, does: string, save: (values: Values, close: () => void) => Promise<Record<string, string> | undefined>) => show((close) => (
    <Dialog title={title} stays onClose={close}><Form fields={fields} start={start} does={does} onCancel={close} onSave={async (values) => await save(values, close) ?? {}} /></Dialog>
  ));
  const who = users.map((one) => one.id);
  const rule = (one?: NodeRecord) => ask(one ? 'Rule' : 'New rule', [
    { id: 'name', name: 'Name', holds: 'text' },
    { id: 'if_from', name: 'From has', holds: 'text', example: 'shop.example, bank' }, { id: 'if_to', name: 'To has', holds: 'text' }, { id: 'if_subject', name: 'Subject has', holds: 'text' }, { id: 'if_words', name: 'Has the words', holds: 'text' }, { id: 'if_files', name: 'Has files', holds: 'bool' },
    { id: 'folder', name: 'Move to', holds: { one_of: ['archive', 'trash', ...folders.filter((each) => !each.label).map((each) => each.id)] }, options: { archive: { name: 'Archive' }, trash: { name: 'Trash' }, ...Object.fromEntries(folders.map((each) => [each.id, { name: each.name }])) } },
    { id: 'labels', name: 'Label', holds: { many: { one_of: folders.filter((each) => each.label).map((each) => each.id) } }, options: Object.fromEntries(folders.map((each) => [each.id, { name: each.name }])), when: () => folders.some((each) => each.label) },
    { id: 'star', name: 'Star', holds: 'bool' }, { id: 'read', name: 'Mark as read', holds: 'bool' }, { id: 'assign', name: 'Give to', holds: 'user', people: who }, { id: 'forward', name: 'Forward to', holds: 'text', example: 'dana@example.org' },
  ], (one?.fields ?? {}) as Values, 'Save', (values, close) => call('save_rule', { ...values, ...(one && { id: one.id }) }, null, close, 'Rule saved'));
  const identity = (one?: NodeRecord) => ask(one ? 'Sender address' : 'Another sender address', [
    { id: 'address', name: 'Address', holds: 'text', required: true, ...(one && isOurs(one) ? { locked: true } : { help: 'Your provider has to allow it.' }) }, { id: 'name', name: 'Name', holds: 'text' }, { id: 'signature', name: 'Signature', holds: 'text', long: true }, { id: 'first', name: 'Use it unless I choose another', holds: 'bool' },
  ], (one?.fields ?? {}) as Values, 'Save', (values, close) => call('save_identity', { ...values, ...(one && { id: one.id }) }, null, close, 'Saved'));
  const choose = (input: Record<string, unknown>) => { client.do('call', { ref: inbox.ref, action: 'choose', input }, { waits: true }); };
  const run = (id: string, on: string) => {
    const action = manifest?.actions.find((one) => one.id === id);
    if (manifest && action) callAction({ client, kind: manifest, action, node: inbox, on });
  };
  const health = status?.health;
  const swipes = [{ id: 'archive', name: 'Archive' }, { id: 'trash', name: 'Trash' }, { id: 'read', name: 'Read' }, { id: 'star', name: 'Star' }, { id: 'none', name: 'Nothing' }] as const;
  return (
    <>
      {!alone && <Heading name={inbox.name} />}
      <Section title="Address">
        {account ? (
          <Facts facts={[
            { name: 'Address', value: text(account, 'address') },
            { name: 'State', value: health === undefined || health === 'fine' ? 'Working' : 'working' in health ? health.working.what : <Status live={{ tone: 'trouble', text: health.stuck.why }} /> },
            { name: 'Servers', value: `${text(account, 'imap_host')}, ${text(account, 'smtp_host')}` },
          ]} />
        ) : ours.length > 0 ? <Text>{`${ours.map((one) => text(one, 'address')).join(', ')} ${ours.length === 1 ? 'is' : 'are'} on a domain that is kept here. Mail comes straight to this server.`}</Text>
          : <Text quiet>{brought.length > 0 ? 'No address is connected. This inbox keeps what was brought in, and cannot send.' : 'This inbox has no address yet.'}</Text>}
        <ActRow>
          {account ? <Act do={{ label: 'Sign in again', icon: Mail, not: needsAdmin, does: () => askConnect({ client, inbox, account }) }} />
            : <Act do={{ label: ours.length > 0 ? 'Add another address' : 'Add an address', icon: Plus, not: needsAdmin, does: () => askAddress({ inbox }) }} />}
          {account && text(account, 'state') !== 'away' && <Act do={{ label: 'Disconnect', not: needsAdmin, does: () => { const it = client.do('call', { ref: inbox.ref, action: 'disconnect', input: {} }); say('Disconnected. The mail stays here.', it.undo); } }} />}
        </ActRow>
      </Section>
      {brought.length > 0 && (
        <Section title="Brought in">
          <List label="Brought in" rows={brought.map((one) => ({ id: one.id, name: text(one, 'source'), note: `${count(Number(one.fields.count ?? 0), 'message')}, by ${users.find((user) => user.id === one.fields.who)?.name ?? 'somebody'}, ${day(Number(one.fields.at ?? 0))}` }))} />
        </Section>
      )}
      {(account || identities.length > 0) && (
        <Section title="Who writes from here">
          <List
            label="Sender addresses" onOpen={(one) => one.does()} rows={identities.map((one) => ({ id: one.id, name: text(one, 'name') || text(one, 'address'), note: text(one, 'name') && text(one, 'address'), ...(one.fields.first === true && { aside: 'First' }), does: () => { if (admin) identity(one); } }))}
            acts={[{ id: 'identity.remove', label: 'Remove', icon: Trash2, not: (one) => (ours.some((each) => each.id === one.id) ? 'Remove it on the page of its domain' : needsAdmin()), does: (one) => run('remove_identity', one.id) }]}
          />
          {account && <ActRow><Act do={{ label: 'Add address', icon: Plus, not: needsAdmin, does: () => identity() }} /></ActRow>}
        </Section>
      )}
      <Section title="Rules">
        {rules.length === 0 ? <Text quiet>A rule files, labels, stars, assigns or forwards new mail by itself.</Text> : (
          <List
            label="Rules" onOpen={(one) => one.does()} rows={rules.map((one) => ({ id: one.id, name: text(one, 'name') || sayRule(one), note: sayRule(one), ...(one.fields.off === true && { aside: 'Off' }), record: one, does: () => { if (can) rule(one); } }))}
            acts={[
              { id: 'rule.now', label: 'Apply to the inbox now', not: needsWrite, does: (one) => run('apply_rule', one.id) },
              { id: 'rule.off', label: 'Switched on', on: (one) => one.record.fields.off !== true, not: needsWrite, does: (one) => { client.do('call', { ref: inbox.ref, action: 'save_rule', input: { id: one.id, off: one.record.fields.off !== true } }); } },
              { id: 'rule.edit', label: 'Change', icon: Pencil, not: needsWrite, does: (one) => rule(one.record) }, '-',
              { id: 'rule.remove', label: 'Remove', icon: Trash2, not: needsWrite, does: (one) => run('remove_rule', one.id) },
            ]}
          />
        )}
        <ActRow><Act do={{ label: 'Add rule', icon: Plus, not: needsWrite, does: () => rule() }} /></ActRow>
      </Section>
      {folders.length > 0 && (
        <Section title="Folders and labels">
          <List
            label="Folders and labels" rows={folders.map((one) => ({ id: one.id, name: one.name, aside: one.label ? 'Label' : 'Folder' }))}
            acts={[{ id: 'folder.rename', label: 'Rename', icon: Pencil, not: needsWrite, does: (one) => run('rename_folder', one.id) }, { id: 'folder.remove', label: 'Remove', icon: Trash2, not: needsWrite, does: (one) => run('remove_folder', one.id) }]}
          />
        </Section>
      )}
      <Section title="Only for you">
        <Form
          key={choices?.id ?? 'none'} start={(choices?.fields ?? {}) as Values} does="Save"
          fields={[{ id: 'name', name: 'Your name on what you send', holds: 'text' }, { id: 'signature', name: 'Your signature', holds: 'text', long: true }]}
          onSave={(values) => { choose({ name: values.name ?? null, signature: values.signature ?? null }); say('Saved'); }}
        />
        <Named name="Tell me about"><OneOf label="Tell me about" value={(text(choices, 'tell') || 'people') as 'all' | 'people' | 'mine' | 'none'} onPick={(tell) => choose({ tell })} options={[{ id: 'all', name: 'All mail' }, { id: 'people', name: 'People' }, { id: 'mine', name: 'Mine' }, { id: 'none', name: 'Nothing' }]} /></Named>
        <Named name="Time to undo sending"><OneOf label="Time to undo sending" value={String(choices?.fields.undo ?? 10)} onPick={(undo) => choose({ undo: Number(undo) })} options={['0', '10', '30', '60'].map((id) => ({ id, name: id === '0' ? 'None' : `${id} s` }))} /></Named>
        <Named name="Swipe left"><OneOf label="Swipe left" value={text(choices, 'left') || 'archive'} onPick={(left) => choose({ left })} options={swipes} /></Named>
        <Named name="Swipe right"><OneOf label="Swipe right" value={text(choices, 'right') || 'read'} onPick={(right) => choose({ right })} options={swipes} /></Named>
      </Section>
    </>
  );
}

function Named({ name, children }: { name: string; children: ReactNode }) {
  return <><Text small quiet>{name}</Text>{children}</>;
}

/** A rule in one line: `From has bank: move, star`. */
export function sayRule(rule: NodeRecord): string {
  const asks = [['if_from', 'From has'], ['if_to', 'To has'], ['if_subject', 'Subject has'], ['if_words', 'Has the words']].flatMap(([field = '', name = '']) => (text(rule, field) ? [`${name} ${text(rule, field)}`] : []));
  if (rule.fields.if_files === true) asks.push('Has files');
  const does = [['folder', 'move'], ['labels', 'label'], ['archive', 'archive'], ['star', 'star'], ['read', 'mark as read'], ['trash', 'throw away'], ['assign', 'assign'], ['forward', 'forward']].flatMap(([field = '', name = '']) => (rule.fields[field] ? [name] : []));
  return `${asks.join(' and ')}: ${does.join(', ') || 'nothing yet'}`;
}

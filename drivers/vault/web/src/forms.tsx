// Adding and changing an entry. The form is covered like everything else when the
// vault locks, and what was typed is still there after somebody showed who they
// are.

import { wrongName } from '@node-black/app';
import { Dialog, type Field, Form, Nothing, say, show, type Values } from '@node-black/ui';
import { Lock } from 'lucide-react';
import { type ReactNode, useRef, useSyncExternalStore } from 'react';
import { readCodes } from './codes.ts';
import { type Entry, type Extra, NAMES, type Sort } from './entries.ts';
import { newPassword, WISH } from './password.ts';
import { type Item, type Session, whyNot } from './session.ts';

/** A dialog about what is in a vault. Once that locks, nothing of it is there any
 * more, and neither is what it is called. */
export function InVault({ session, title, stays = false, onClose, children }: { session: Session; title: string; stays?: boolean; onClose: () => void; children: () => ReactNode }) {
  const state = useSyncExternalStore(session.subscribe, session.get);
  const isOpen = state.at === 'open';
  return (
    <Dialog title={isOpen ? title : 'Locked'} stays={stays} onClose={onClose}>
      {isOpen ? children() : <Nothing icon={Lock} title="The vault is locked" act={{ label: 'Open it', does: () => void session.open(true) }}>What you typed is still here.</Nothing>}
    </Dialog>
  );
}

const text = (values: Values, id: string): string => { const value = values[id]; return typeof value === 'string' ? value : ''; };
const lines = (all: string): string[] => all.split('\n').map((one) => one.trim()).filter(Boolean);

function fieldsFor(sort: Sort, extras: readonly Extra[], sections: readonly string[]): Field[] {
  const section: Field = { id: 'section', name: 'Section', holds: 'text', example: sections[0] ?? 'Work' };
  const notes: Field = { id: 'notes', name: 'Notes', holds: 'text', long: true };
  if (sort === 'variable') return [{ id: 'title', name: 'Name', holds: 'text', required: true, example: 'DATABASE_URL' }, { id: 'value', name: 'Value', holds: 'text', long: true }, section, notes];
  const own = extras.map((one, i): Field => ({ id: `extra.${i}`, name: one.name || 'Field', holds: one.hidden ? 'secret' : 'text', ...(one.hidden && { peeks: true }), help: 'Leave it empty to remove it' }));
  const more: Field[] = [
    { id: 'new.name', name: 'Another field', holds: 'text', example: 'PIN, member number' },
    { id: 'new.value', name: 'What is in it', holds: 'secret', peeks: true, when: (values) => text(values, 'new.name') !== '' },
  ];
  const title: Field = { id: 'title', name: 'Title', holds: 'text', required: true, example: sort === 'note' ? 'Alarm of the boathouse' : 'Harbor' };
  if (sort === 'note') return [title, { ...notes, name: 'Note' }, section, ...own, ...more];
  return [
    title,
    { id: 'user', name: 'User name', holds: 'text', example: 'sam@example.org' },
    ...(sort === 'login' ? [{ id: 'password', name: 'Password', holds: 'secret', peeks: true, makes: { label: 'Make one', does: () => newPassword(WISH) } } satisfies Field, { id: 'totp', name: 'Authenticator code', holds: 'secret', peeks: true, help: 'The secret that the site shows, or the address in its picture' } satisfies Field] : []),
    { id: 'addresses', name: 'Addresses', holds: 'text', long: true, example: 'harbor.example.org, one on each line' },
    section, notes, ...own, ...more,
  ];
}

const startOf = (entry: Entry): Values => ({
  title: entry.title, section: entry.section ?? '', user: entry.user ?? '', password: entry.password ?? '', totp: entry.totp ?? '', notes: entry.notes ?? '', value: entry.value ?? '', addresses: (entry.addresses ?? []).join('\n'),
  ...Object.fromEntries((entry.fields ?? []).map((one, i) => [`extra.${i}`, one.value])),
});

function entryFrom(before: Entry, values: Values): Entry {
  const fields = [
    ...(before.fields ?? []).flatMap((one, i): Extra[] => { const value = text(values, `extra.${i}`); return value ? [{ ...one, value }] : []; }),
    ...(text(values, 'new.name') && text(values, 'new.value') ? [{ name: text(values, 'new.name').trim(), value: text(values, 'new.value'), hidden: true }] : []),
  ];
  return { sort: before.sort, title: text(values, 'title').trim(), section: text(values, 'section').trim(), user: text(values, 'user').trim(), password: text(values, 'password'), totp: text(values, 'totp').trim(), notes: text(values, 'notes'), value: text(values, 'value'), addresses: lines(text(values, 'addresses')), fields, passkey: before.passkey };
}

function wrongIn(entry: Entry): Record<string, string> | undefined {
  if (entry.sort === 'variable') { const why = wrongName(entry.title); return why ? { title: why } : undefined; }
  if (entry.totp) try { readCodes(entry.totp); } catch (e) { return { totp: whyNot(e) }; }
  return undefined;
}

/** Asks for an entry, a new one or one there is. */
export function askEntry(session: Session, sort: Sort, sections: readonly string[], change?: { item: Item; entry: Entry }, section = ''): void {
  show((close) => <AskEntry session={session} sort={sort} section={section} sections={sections} change={change} onClose={close} />);
}

function AskEntry({ session, sort, section, sections, change, onClose }: { session: Session; sort: Sort; section: string; sections: readonly string[]; change: { item: Item; entry: Entry } | undefined; onClose: () => void }) {
  const before: Entry = change?.entry ?? { sort, title: '', section };
  const typed = useRef<Values>(startOf(before));
  const name = NAMES[sort].one.toLowerCase();
  return (
    <InVault session={session} title={change ? change.entry.title : `New ${name}`} stays onClose={onClose}>
      {() => (
        <Form
          fields={fieldsFor(sort, before.fields ?? [], sections)} start={typed.current} onChange={(values) => { typed.current = values; }} does={change ? 'Save' : 'Add it'} onCancel={onClose}
          onSave={async (values) => {
            const entry = entryFrom(before, values);
            const wrong = wrongIn(entry);
            if (wrong) return wrong;
            try {
              const done = change ? await session.change(change.item, before, entry) : await session.add([entry]);
              if (!done) return undefined;
            } catch (e) {
              return { '': whyNot(e) };
            }
            onClose();
            say(change ? `${entry.title} changed` : `${entry.title} added`);
            return undefined;
          }}
        />
      )}
    </InVault>
  );
}

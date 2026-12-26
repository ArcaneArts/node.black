// What starts it: something that happens somewhere, a time, or somebody.

import type { Entry, Kind } from '@node-black/client';
import { Act, Dialog, type Field, Form, OneOf, show, Text } from '@node-black/ui';
import { type ReactNode, useState } from 'react';
import type { Start } from './model.ts';

const NODES: Record<string, string> = { made: 'Something is made in it', wrote: 'Something in it is changed', moved: 'Something is moved', shared: 'Something is shared', trashed: 'Something goes to the trash' };
const RECORDS: Record<string, string> = { added: 'arrives', changed: 'changes', removed: 'is removed' };
const words = (id: string): string => id.replaceAll('_', ' ');

/** Everything that can happen at a place, by what a form calls it. The records of
 * a kind come first, because that is what people wait for. */
export function happens(kind: Kind | undefined): Record<string, string> {
  const records = (kind?.records ?? []).filter((one) => !one.personal);
  return {
    ...Object.fromEntries(records.flatMap((one) => Object.entries(RECORDS).map(([what, says]) => [`${what} ${one.id}`, `A ${words(one.id)} ${says}`]))),
    ...(kind?.holds_nodes || records.length === 0 ? NODES : { moved: 'It is moved', trashed: 'It goes to the trash' }),
  };
}

export interface Picked { ref: string; name: string; kind: Kind | undefined }

/** Asks what starts it. `pick` opens the picker for a place, and gives it with its
 * kind. */
export function openStart({ start, at, pick, zone, onSave }: {
  start: Start | null;
  /** The place it waits at now, if this person can open it. */
  at: Picked | null;
  pick: (done: (to: Picked) => void) => void;
  zone: string;
  onSave: (start: Start) => void;
}): void {
  show((close) => <StartDialog start={start} at={at} pick={pick} zone={zone} onSave={onSave} close={close} />);
}

function StartDialog({ start, at, pick, zone, onSave, close }: Parameters<typeof openStart>[0] & { close: () => void }): ReactNode {
  const [when, setWhen] = useState<Start['when']>(start?.when ?? 'happens');
  const [place, setPlace] = useState(at);
  const save = (next: Start) => {
    // The conditions stay with the place they are about.
    const same = next.when === start?.when && next.at === start?.at && next.record === start?.record;
    onSave({ ...next, ...(same && start?.only && { only: start.only }) });
    close();
  };
  const can = happens(place?.kind);
  const changes = (now: string): string | undefined => (now.startsWith('changed ') ? now.slice(8) : undefined);
  const fieldsOf = (record: string) => place?.kind?.records.find((one) => one.id === record)?.fields.filter((one) => !one.worked_out) ?? [];
  const kept = start?.when === 'happens' && place?.ref === start.at;
  const fields: Field[] = [
    { id: 'what', name: 'What happens', holds: { one_of: Object.keys(can) }, required: true, options: Object.fromEntries(Object.entries(can).map(([id, name]) => [id, { name }])) },
    ...(place?.kind?.records ?? []).map((record): Field => ({
      id: `field ${record.id}`, name: 'Only if this changes', holds: { one_of: fieldsOf(record.id).map((one) => one.id) }, when: (now) => changes(String(now.what)) === record.id,
      options: Object.fromEntries(fieldsOf(record.id).map((one) => [one.id, { name: one.name }])),
    })),
    { id: 'to', name: 'And only to this', holds: 'text', when: (now) => { const record = changes(String(now.what)); return record !== undefined && !!now[`field ${record}`]; } },
  ];
  return (
    <Dialog title="What starts it" stays onClose={close}>
      <OneOf
        label="When" value={when} onPick={setWhen}
        options={[{ id: 'happens', name: 'Something happens' }, { id: 'time', name: 'A time' }, { id: 'hand', name: 'Somebody' }]}
      />
      {when === 'happens' && (
        <>
          <Act do={{ label: place ? `In ${place.name}` : 'Choose where', does: () => pick(setPlace) }} />
          {place && (
            <Form
              key={place.ref} fields={fields} does="Save" onCancel={close}
              start={kept ? { what: start.record ? `${start.what} ${start.record}` : start.what ?? null, ...(start.record && start.field && { [`field ${start.record}`]: start.field }), to: (start.to as string | undefined) ?? null } : {}}
              onSave={(values) => {
                const [what = '', record] = String(values.what).split(' ');
                const field = record && what === 'changed' ? values[`field ${record}`] : null;
                save({ when: 'happens', at: place.ref, what, ...(record && { record }), ...(field && { field: String(field), ...(values.to && { to: values.to }) }) });
              }}
            />
          )}
        </>
      )}
      {when === 'time' && (
        <Form
          does="Save" onCancel={close}
          start={start?.when === 'time' ? { first: start.first ?? null, unit: start.every?.unit ?? 'never', n: start.every?.n ?? 1, days: start.every?.days ?? [] } : { unit: 'days', n: 1 }}
          fields={[
            { id: 'first', name: 'First', holds: 'time', required: true },
            { id: 'unit', name: 'Again', holds: { one_of: ['never', 'hours', 'days', 'weeks', 'months'] }, required: true, options: { never: { name: 'Never' }, hours: { name: 'Hours' }, days: { name: 'Days' }, weeks: { name: 'Weeks' }, months: { name: 'Months' } } },
            { id: 'n', name: 'Every', holds: 'number', when: (now) => now.unit !== 'never' },
            { id: 'days', name: 'On these days', holds: { many: { one_of: ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'] } }, when: (now) => now.unit === 'weeks', options: { mon: { name: 'Mon' }, tue: { name: 'Tue' }, wed: { name: 'Wed' }, thu: { name: 'Thu' }, fri: { name: 'Fri' }, sat: { name: 'Sat' }, sun: { name: 'Sun' } } },
          ]}
          onSave={({ first, unit, n, days }) => save({
            when: 'time', first: Number(first), zone: start?.zone || zone,
            ...(unit !== 'never' && { every: { unit: String(unit), n: Number(n) || 1, ...(unit === 'weeks' && Array.isArray(days) && days.length > 0 && { days: days as string[] }) } }),
          })}
        />
      )}
      {when === 'hand' && (
        <>
          <Text quiet>It runs when somebody presses Run now.</Text>
          <Act main do={{ label: 'Save', does: () => save({ when: 'hand' }) }} />
        </>
      )}
    </Dialog>
  );
}

/** Why a place is no use to wait at. */
export const waitsAt = (node: Entry): string | undefined => (node.kind === 'automation' ? 'Automations do not wait for each other' : undefined);

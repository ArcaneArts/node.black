// A view as a board: a lane for each status, or for whatever it is grouped by.

import { type Acts, Board, type Card, Dialog, say as tell, show, useWords } from '@node-black/ui';
import { Archive, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useMemo } from 'react';
import type { OnRows } from './acts.tsx';
import { cardOf, smallOf } from './card.ts';
import { moveRows, type Table } from './change.ts';
import { lanesOf, placeIn, valueIn, whyNot } from './lanes.ts';
import type { Column, Field, Looked, Row, Value, View } from './model.ts';
import { QuickAdd } from './quick-add.tsx';
import type { RowStore } from './rows.ts';
import { isDate, isPeople, type Names, sayDate } from './say.ts';
import type { Steps } from './undo.ts';

/** Cards that are drawn in one lane. A lane that is longer than this is read as
 * a list or in the grid. */
const MOST = 100;

interface Shown { id: string; row: Row | undefined }

export function BoardView({ label, table, fields, columns, view, grouped, looked, store, names, steps, people, now, may, onOpen, onAdd, drop }: {
  label: string;
  table: Table;
  fields: readonly Field[];
  columns: readonly Column[];
  view: View | undefined;
  grouped: Field | undefined;
  looked: Looked;
  store: RowStore;
  names: Names;
  steps: Steps;
  people: readonly { id: string; name: string }[];
  now: number;
  may: boolean;
  onOpen: (id: string) => void;
  onAdd: (values: Record<string, Value>, where: { group: number }) => void;
  drop: OnRows['drop'];
}) {
  const words = useWords();
  const called = useCallback((value: Value, name: string) => (grouped && isPeople(grouped) ? names.person(String(value)) : grouped && isDate(grouped) ? sayDate(value, names.words) : name), [grouped, names]);
  const lanes = useMemo(() => lanesOf(looked, grouped, called, MOST), [looked, grouped, called]);
  const wanted = useMemo(() => lanes.flatMap((one) => one.ids), [lanes]);
  useEffect(() => store.see(wanted), [store, wanted]);
  const draw = useCallback(({ id, row }: Shown): Card => (row ? cardOf(smallOf(row, columns, words, now, grouped?.id)) : { id, name: ' ' }), [columns, words, now, grouped]);
  const not = !may ? 'Needs Write' : whyNot(grouped);
  const sorted = Array.isArray(view?.fields.sort) && view.fields.sort.length > 0;

  const acts = useMemo((): Acts<Shown> => {
    const write = () => (may ? undefined : 'Needs Write');
    return [
      { id: 'card.archive', label: 'Archive', icon: Archive, not: write, does: ({ id }) => drop([id], 'archive') },
      { id: 'card.remove', label: 'Remove', icon: Trash2, keys: 'Backspace', not: write, does: ({ id }) => drop([id], 'remove') },
    ];
  }, [may, drop]);

  const move = ({ id, row }: Shown, to: string, before: string | null) => {
    const [from, lane] = [lanes.find((one) => one.ids.includes(id)), lanes[Number(to)]];
    if (!lane || !from || !grouped || !row) return;
    if (sorted && from === lane) return void tell('This view is sorted, so a card has no place of its own.');
    const value = valueIn(grouped, row.values[grouped.id], from.value, lane.value);
    steps.do(() => moveRows(table, [id], { ...placeIn(lane, before, sorted, id), group: Number(to), ...(from !== lane && { set: { row: id, field: grouped, value } }) }));
  };
  const add = (to: string) => {
    const lane = lanes[Number(to)];
    show((close) => (
      <Dialog title={`Add to ${lane?.name ?? ''}`} onClose={close}>
        <QuickAdd starts fields={fields} people={people} now={now} onAdd={(values) => onAdd(values, { group: Number(to) })} onLeave={close} />
      </Dialog>
    ));
  };
  return (
    <Board
      label={label}
      lanes={lanes.map(({ id, name, tint, ids }) => ({ id, name, tint, cards: ids.map((one): Shown => ({ id: one, row: store.row(one) })), not }))}
      draw={draw} onOpen={({ id }) => onOpen(id)}
      acts={acts}
      {...(!not && { onMove: move, onAdd: add })}
    />
  );
}

// The list under a cell that is being changed: choices, people, rows of another
// table, or a month. The field in the grid keeps the keyboard, so what is typed
// there narrows the list, and Enter takes the one that is marked.

import { useAsk } from '@node-black/client';
import { Face, Month, useWords } from '@node-black/ui';
import { Check } from 'lucide-react';
import { useEffect, useMemo, useRef } from 'react';
import { Pill } from './cell.tsx';
import type { Field, Looked } from './model.ts';
import type { Names } from './say.ts';

export interface Found {
  id: string;
  name: string;
}
const like = (name: string, text: string): boolean => {
  const [all, typed] = [name.toLowerCase(), text.trim().toLowerCase()];
  return all.startsWith(typed) || all.split(/[\s/-]+/).some((word) => word.startsWith(typed));
};

/** Types that are chosen from a list and not written. */
export const chosen = (field: Field): boolean => ['status', 'one_of', 'several_of', 'person', 'relation'].includes(field.type);
export const holdsSeveral = (field: Field): boolean => field.type === 'several_of' || (field.many && ['person', 'relation'].includes(field.type));

/** What fits the words that were typed. */
export function useFound(node: string, field: Field | undefined, text: string, people: readonly string[], names: Names): readonly Found[] {
  const relation = field?.type === 'relation';
  const { data } = useAsk('call', relation ? { ref: (field.to || node) as `node:${string}`, action: 'look', input: { fields: ['title'], limit: 20, ...(text.trim() && { search: text.trim() }) } } : null);
  return useMemo(() => {
    if (!field) return [];
    if (field.type === 'person') return people.map((id) => ({ id, name: names.person(id) })).filter((one) => like(one.name, text));
    if (relation) return ((data?.reply as Looked | undefined)?.rows ?? []).map((row) => ({ id: `${field.to || node}#row/${row.id}`, name: String(row.values.title ?? 'No name') }));
    const found = field.options.filter((one) => like(one.name, text));
    const typed = text.trim();
    // A new choice is made by typing it, except for a status.
    return field.type === 'status' || typed === '' || field.options.some((one) => one.name.toLowerCase() === typed.toLowerCase()) ? found : [...found, { id: '', name: typed }];
  }, [field, text, people, names, relation, data, node]);
}

// inside a canvas: the list under a cell
export function FoundList({ id, field, found, at, value, onAt, onPick }: { id: string; field: Field; found: readonly Found[]; at: number; value: readonly string[]; onAt: (at: number) => void; onPick: (one: Found) => void }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => { box.current?.children[at]?.scrollIntoView({ block: 'nearest' }); }, [at]);
  return (
    <div className="tb-found" ref={box} id={id} role="listbox" aria-label={field.name} aria-multiselectable={holdsSeveral(field) || undefined}>
      {found.slice(0, 60).map((one, i) => {
        const choice = field.options.find((each) => each.id === one.id);
        return (
          <button
            key={one.id || 'new'} id={`${id}-${i}`} type="button" role="option" tabIndex={-1} aria-selected={value.includes(one.id)} data-at={i === at || undefined}
            onPointerMove={() => i !== at && onAt(i)} onClick={() => onPick(one)}
          >
            {field.type === 'person' && <Face who={one.id} size="small" />}
            {choice ? <Pill name={one.name} tint={choice.tint} group={field.type === 'status' ? choice.group : ''} /> : <span>{one.id === '' ? `Add ${one.name}` : one.name}</span>}
            {value.includes(one.id) && <Check size={15} aria-hidden />}
          </button>
        );
      })}
      {found.length === 0 && <p>Nothing found</p>}
    </div>
  );
}

// inside a canvas: the month under a date
export function DayList({ value, understood, onPick }: { value: number | null; understood: number | undefined; onPick: (day: string) => void }) {
  const { date, heading } = useWords();
  return (
    <div className="tb-days" onPointerDown={(e) => e.preventDefault()}>
      {understood !== undefined && <p>{heading(understood)}</p>}
      <Month key={value ?? 0} value={value} onPick={(day) => onPick(date(day))} />
    </div>
  );
}

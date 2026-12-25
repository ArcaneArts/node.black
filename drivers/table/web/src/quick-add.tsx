// The field that takes a whole task in one line: `Call Noor tomorrow @dana !high`.
// What was understood stands under it. Pressing one says that it is part of the
// name, and leaves it there.

import { Canvas, Tag, useWords } from '@node-black/ui';
import { CalendarDays, Plus, X } from 'lucide-react';
import { type Ref, useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react';
import { knownIn, sayMark, valuesOf } from './adds.ts';
import { choiceOf } from './change.ts';
import type { Field, Value } from './model.ts';
import { readQuick } from './quick.ts';
import './table.css';

export interface QuickHandle { focus: () => void }

const NOT: ReadonlySet<string> = new Set();

export function QuickAdd({ fields, people, now, onAdd, onLeave, label = 'Add a row', starts = false, ref }: {
  fields: readonly Field[];
  people: readonly { id: string; name: string }[];
  now: number;
  onAdd: (values: Record<string, Value>) => void;
  onLeave?: () => void;
  label?: string;
  /** Has the keyboard as soon as it is there. */
  starts?: boolean;
  ref?: Ref<QuickHandle>;
}) {
  const [text, setText] = useState('');
  const [not, setNot] = useState(NOT);
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => { if (starts) field.current?.focus(); }, [starts]);
  useImperativeHandle(ref, () => ({ focus: () => field.current?.focus() }), []);
  const { fromDate, heading } = useWords();
  const known = useMemo(() => knownIn(fields, people, now), [fields, people, now]);
  const quick = useMemo(() => readQuick(text, known, not), [text, known, not]);
  const add = () => {
    if (quick.title === '') return;
    onAdd(valuesOf(quick, fields));
    setText('');
    setNot(NOT);
    // The next one is typed right away, so the field stays in sight.
    requestAnimationFrame(() => field.current?.scrollIntoView({ block: 'nearest' }));
  };
  const day = (date: string) => heading(fromDate(date) ?? now);
  return (
    <Canvas reason="A field that marks the day, the people and the choices in what is typed" label={label}>
      <div className="tb-quick">
        <Plus size={15} aria-hidden />
        <input
          ref={field} value={text} placeholder={label} aria-label={label} autoComplete="off" enterKeyHint="done"
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            // While Japanese or Chinese is put together, Enter belongs to that.
            if (e.nativeEvent.isComposing) return;
            if (e.key === 'Enter') { e.preventDefault(); add(); }
            if (e.key === 'Escape') { e.preventDefault(); if (text) setText(''); else { field.current?.blur(); onLeave?.(); } }
          }}
        />
        {quick.marks.length > 0 && (
          <span className="tb-marks" role="status">
            {quick.marks.map((mark) => {
              const said = sayMark(mark, known, day);
              const tint = mark.is === 'choice' ? choiceOf(fields.find((one) => one.id === mark.field)!, mark.id)?.tint : undefined;
              return (
                <button key={mark.from} type="button" title="Keep this in the name" aria-label={`${said}. Keep this in the name`} onClick={() => { setNot(new Set([...not, text.slice(mark.from, mark.to)])); field.current?.focus(); }}>
                  <Tag tint={tint} icon={mark.is === 'date' ? CalendarDays : undefined}>{said}</Tag><X size={11} aria-hidden />
                </button>
              );
            })}
          </span>
        )}
      </div>
    </Canvas>
  );
}

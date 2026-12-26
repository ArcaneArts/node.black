// Choosing: on or off, one of a few, several of a few.

import { Check } from 'lucide-react';
import { type KeyboardEvent, type ReactNode, useId } from 'react';
import './choose.css';
import { type Shade, tintColor } from './colors.ts';
import type { Icon, Tint } from './types.ts';

/** Something that is on or off, and changes the moment it is pressed. */
export function Switch({ name, note, on, onSwitch, not }: {
  name: string;
  /** What it means right now. */
  note?: ReactNode;
  on: boolean;
  onSwitch: (on: boolean) => void;
  /** Why it cannot be changed. */
  not?: string | undefined;
}) {
  return (
    <label className="nb-switch-row" title={not}>
      <b>{name}</b>
      <input type="checkbox" role="switch" className="nb-switch" checked={on} disabled={not !== undefined} onChange={() => onSwitch(!on)} />
      {(not ?? note) && <small>{not ?? note}</small>}
    </label>
  );
}

export interface Option<Id extends string = string> {
  id: Id;
  name: string;
  /** What choosing it means, in plain words. */
  note?: string | undefined;
  icon?: Icon | undefined;
  tint?: Tint | Shade | undefined;
  /** Why it cannot be chosen. It stays, dimmed. */
  not?: string | undefined;
}

/** Moves with the arrow keys. */
function arrows(e: KeyboardEvent<HTMLElement>, chooses: boolean) {
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
  if (!step) return;
  const all = [...e.currentTarget.querySelectorAll<HTMLElement>('[role=radio]:not(:disabled)')];
  const at = all.findIndex((one) => one === document.activeElement);
  const to = all[(at + step + all.length) % all.length];
  e.preventDefault();
  e.stopPropagation();
  to?.focus();
  if (chooses) to?.click();
}

/** One of a few, all in sight. With notes they stand under each other, and
 * without they share a line. For more than five, use `PickOne`. */
export function OneOf<Id extends string>({ label, options, value, onPick, careful = false }: {
  /** What is being decided, for someone who cannot see it. */
  label: string;
  options: readonly Option<Id>[];
  value: Id | null;
  onPick: (id: Id) => void;
  /** Choosing changes something at once, such as someone's access. The arrow
   * keys then only move, and Space chooses. */
  careful?: boolean;
}) {
  const explains = options.some((one) => one.note);
  const free = options.find((one) => one.not === undefined);
  return (
    <div className="nb-one-of" data-explains={explains || undefined} role="radiogroup" aria-label={label} onKeyDown={(e) => arrows(e, !careful)} style={{ '--of': options.length }}>
      {options.map(({ id, name, note, icon: Shape, not }) => (
        <button key={id} type="button" role="radio" aria-checked={value === id} disabled={not !== undefined} title={explains ? undefined : not} tabIndex={(value === null ? id === free?.id : value === id) ? 0 : -1} onClick={() => onPick(id)}>
          {Shape && <Shape size={16} aria-hidden />}
          <b>{name}</b>
          {explains && <span>{not ?? note}</span>}
          {explains && value === id && <Check size={16} aria-hidden />}
        </button>
      ))}
    </div>
  );
}

/** Any number of a few, all in sight, such as the days of a week or labels. */
export function SomeOf<Id extends string>({ label, options, value, onPick }: {
  label: string;
  options: readonly Option<Id>[];
  value: readonly Id[];
  onPick: (ids: Id[]) => void;
}) {
  const id = useId();
  return (
    <div className="nb-some-of" role="group" aria-label={label}>
      {options.map((one) => {
        const on = value.includes(one.id);
        return (
          <button
            key={one.id} id={`${id}-${one.id}`} type="button" aria-pressed={on} disabled={one.not !== undefined} title={one.not ?? one.note}
            style={one.tint && { '--tint': tintColor(one.tint) }}
            onClick={() => onPick(on ? value.filter((other) => other !== one.id) : options.filter((other) => other.id === one.id || value.includes(other.id)).map((other) => other.id))}
          >
            {one.tint && <i aria-hidden />}{one.name}
          </button>
        );
      })}
    </div>
  );
}

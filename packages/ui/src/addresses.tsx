// Mail addresses, several in one field. Used for letters and for guests.

import { X } from 'lucide-react';
import { type ReactNode, type Ref, useId, useImperativeHandle, useRef, useState } from 'react';
import './addresses.css';
import { type Lead, LeadMark } from './marks.tsx';

/** Somebody who can get mail. They may have no account here. */
export interface Address {
  name?: string | undefined;
  address: string;
}

/** Somebody to offer while an address is typed. */
export interface Reachable extends Lead {
  id: string;
  name: string;
  address: string;
}

/** Takes a text apart that somebody typed or pasted, such as
 * `Dana <dana@x.org>, lee@x.org`. A comma inside quotes belongs to a name. */
export function readAddresses(text: string): Address[] {
  const parts: string[] = [];
  let part = '';
  let quoted = false;
  for (const c of text) {
    if (c === '"') quoted = !quoted;
    if (!quoted && (c === ',' || c === ';' || c === '\n')) {
      parts.push(part);
      part = '';
    } else part += c;
  }
  return [...parts, part].flatMap((one): Address[] => {
    const trimmed = one.trim();
    if (!trimmed) return [];
    const inside = /^(.*)<([^<>]*)>$/.exec(trimmed);
    if (!inside) return [{ address: trimmed }];
    const name = (inside[1] ?? '').trim().replace(/^"(.*)"$/, '$1').trim();
    return [{ ...(name && { name }), address: (inside[2] ?? '').trim() }];
  });
}

/** `Dana <dana@x.org>`, the way it is written in a letter. */
export const writeAddress = ({ name, address }: Address): string => (name ? `${/[,;<>"]/.test(name) ? `"${name.replaceAll('"', '')}"` : name} <${address}>` : address);

/** What is wrong with an address, or nothing. The server has the last word. */
export const wrongAddress = (address: string): string | undefined => (/^[^\s@<>(),;:"[\]\\]+@[^\s@.]+(\.[^\s@.]+)+$/.test(address) ? undefined : 'This is not an address');

/** A field for one or several mail addresses. Enter, Tab, a comma or a space
 * after an address makes it a piece. Backspace takes the last one back. */
export function Addresses({ label, value, onChange, suggest, first = false, lead, tools, id, ref }: {
  /** `To`, `Guests` */
  label: string;
  value: readonly Address[];
  onChange: (value: readonly Address[]) => void;
  /** People to offer for what was typed. */
  suggest?: ((typed: string) => readonly Reachable[]) | undefined;
  /** Where the cursor is when it appears. */
  first?: boolean;
  /** Shows the label in front, inside the field, as in a letter. */
  lead?: boolean;
  /** At the end of the field, `<Act plain …/>`. */
  tools?: ReactNode;
  id?: string;
  ref?: Ref<{ focus: () => void }>;
}) {
  const [text, setText] = useState('');
  const [at, setAt] = useState(0);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLInputElement>(null);
  const list = useId();
  useImperativeHandle(ref, () => ({ focus: () => box.current?.focus() }), []);
  const has = (address: string) => value.some((one) => one.address.toLowerCase() === address.toLowerCase());
  const offers = open && text.trim() ? (suggest?.(text.trim()) ?? []).filter((one) => !has(one.address)).slice(0, 7) : [];
  const chosen = offers[Math.min(at, offers.length - 1)];

  const write = (to: string) => {
    setText(to);
    setAt(0);
    setOpen(true);
  };
  /** Turns a text into pieces. Nobody is in it twice. */
  const add = (all: readonly Address[]) => {
    const seen = new Set(value.map((one) => one.address.toLowerCase()));
    const fresh = all.filter((one) => !seen.has(one.address.toLowerCase()) && seen.add(one.address.toLowerCase()));
    if (fresh.length > 0) onChange([...value, ...fresh]);
    write('');
    setOpen(false);
  };
  const take = ({ name, address }: Reachable) => add([{ name: name === address ? undefined : name, address }]);
  const without = (i: number) => {
    onChange(value.filter((_, n) => n !== i));
    box.current?.focus();
  };
  return (
    // Pressing beside the pieces is pressing the field.
    <div className="nb-addresses" data-lead={lead || undefined} onMouseDown={(e) => { if (e.target === e.currentTarget) { e.preventDefault(); box.current?.focus(); } }}>
      {lead && <label className="nb-addresses-lead" htmlFor={id ?? list}>{label}</label>}
      {value.map((one, i) => {
        const wrong = wrongAddress(one.address);
        return (
          <span key={`${one.address}${i}`} className="nb-address" data-wrong={wrong !== undefined || undefined} title={wrong ?? one.address}>
            <span>{one.name ?? one.address}</span>
            {wrong && <span className="nb-hidden">{wrong}</span>}
            <button type="button" tabIndex={-1} aria-label={`Leave out ${one.name ?? one.address}`} onClick={() => without(i)}><X size={12} /></button>
          </span>
        );
      })}
      <input
        ref={box} id={id ?? list} data-first={first || undefined} value={text} type="text" inputMode="email" autoComplete="off" autoCapitalize="none" spellCheck={false}
        role="combobox" aria-label={label} aria-expanded={offers.length > 0} aria-autocomplete="list" aria-controls={`${list}-all`} aria-activedescendant={chosen ? `${list}-${chosen.id}` : undefined}
        onChange={(e) => {
          const to = e.target.value;
          // A comma ends one, and so does a space after something complete.
          if (/[,;]$/.test(to) || (/\s$/.test(to) && !wrongAddress(to.trim()))) add(readAddresses(to));
          else write(to);
        }}
        onPaste={(e) => {
          const pasted = readAddresses(e.clipboardData.getData('text'));
          if (pasted.length < 2 && pasted.every((one) => wrongAddress(one.address))) return;
          e.preventDefault();
          add(pasted);
        }}
        onBlur={() => { if (text.trim()) add(readAddresses(text)); setOpen(false); }}
        onKeyDown={(e) => {
          if (e.nativeEvent.isComposing) return;
          if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && offers.length > 0) {
            e.preventDefault();
            setAt((now) => (now + (e.key === 'ArrowDown' ? 1 : -1) + offers.length) % offers.length);
          } else if ((e.key === 'Enter' || e.key === 'Tab') && text.trim()) {
            e.preventDefault();
            if (chosen) take(chosen);
            else add(readAddresses(text));
          } else if (e.key === 'Escape' && offers.length > 0) {
            e.preventDefault();
            e.stopPropagation();
            setOpen(false);
          } else if (e.key === 'Backspace' && text === '' && value.length > 0) {
            e.preventDefault();
            onChange(value.slice(0, -1));
          }
        }}
      />
      {tools && <span className="nb-addresses-tools">{tools}</span>}
      <div id={`${list}-all`} role="listbox" aria-label={label} className="nb-address-offers nb-glass" hidden={offers.length === 0}>
        {offers.map((one) => (
          <div
            key={one.id} id={`${list}-${one.id}`} role="option" aria-selected={one === chosen}
            onMouseDown={(e) => { e.preventDefault(); take(one); }}
          >
            <LeadMark lead={one} size={18} /><span>{one.name}</span><small>{one.address}</small>
          </div>
        ))}
      </div>
    </div>
  );
}

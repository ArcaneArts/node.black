// A form made from the definitions of its fields, the same ones a driver
// declares for its actions and records.

import { Braces, Eye, EyeOff, Paperclip, X } from 'lucide-react';
import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import './form.css';
import { ActMenu } from './acts.tsx';
import { Addresses, type Reachable, readAddresses, wrongAddress, writeAddress } from './addresses.tsx';
import { OneOf, SomeOf, Switch } from './choose.tsx';
import { useUnseen } from './covered.tsx';
import { useHost, useWords } from './host.tsx';
import { type Lead, LeadMark } from './marks.tsx';
import { PickOne, PickPerson, PickTime } from './pick.tsx';
import type { Tint } from './types.ts';
import { size } from './words.ts';

/** What a field can hold. The same words as `Holds` in the driver contract, and
 * `address`, which is a text there. */
export type Holds = 'text' | 'address' | 'number' | 'bool' | 'time' | 'date' | 'user' | 'node' | 'blob' | 'secret' | 'any' | { one_of: readonly string[] } | { many: Holds };

export interface Field {
  id: string;
  name: string;
  holds: Holds;
  required?: boolean | undefined;
  /** One short sentence under it, only where the name is not enough. */
  help?: string | undefined;
  /** An example, not an instruction. */
  example?: string | undefined;
  /** Text of more than one line. */
  long?: boolean | undefined;
  /** What a password manager may put in. `one-time-code` is what an authenticator
   * app shows, and gets the keys for digits. */
  fills?: 'username' | 'one-time-code' | undefined;
  /** Shown, and not to be changed. */
  locked?: boolean | undefined;
  /** After a number: `GB`, `minutes`. */
  unit?: string | undefined;
  /** For one of a list: what each is called, means and looks like. */
  options?: Readonly<Record<string, { name?: string; note?: string; tint?: Tint; not?: string }>> | undefined;
  /** For users: who can be picked. */
  people?: readonly string[] | undefined;
  /** For addresses: people to offer, by what was typed. */
  suggest?: ((typed: string) => readonly Reachable[]) | undefined;
  /** For a node: opens the picker, such as `PickPlace`. */
  pick?: ((done: (ref: string) => void) => void) | undefined;
  /** For a node: how the picked one looks. */
  shows?: ((ref: string) => Lead & { name: string }) | undefined;
  /** For text: what can be put into it, such as a value that is only known
   * later. A button beside the name lists them. `text` goes in where the cursor
   * is. */
  puts?: readonly { text: string; name: string; group?: string }[] | undefined;
  /** What counts and is shown as chosen until somebody chooses something else. It is
   * not among the values that `onSave` gets. */
  usual?: Value | undefined;
  /** For a secret: fills it with a new one. A button beside the name, which also
   * shows it. */
  makes?: { label: string; does: () => string } | undefined;
  /** For a secret: it can be looked at while it is typed. */
  peeks?: boolean | undefined;
  /** Shown only when this is true of what was filled in so far. */
  when?: ((values: Values) => boolean) | undefined;
}

export type Value = string | number | boolean | File | null | readonly Value[];
export type Values = Readonly<Record<string, Value | undefined>>;

const isEmpty = (value: Value | undefined): boolean => value === undefined || value === null || value === '' || (Array.isArray(value) && value.length === 0);
const texts = (value: Value | undefined): string[] => (Array.isArray(value) ? value.filter((one): one is string => typeof one === 'string') : typeof value === 'string' && value ? [value] : []);

/** The first thing wrong with a field, or nothing. */
export function wrongWith(field: Field, value: Value | undefined): string | undefined {
  // `Do you come? is needed` is no sentence.
  if (field.required && isEmpty(value) && isEmpty(field.usual)) return /[?!.:]$/.test(field.name.trim()) ? 'This needs an answer' : `${field.name} is needed`;
  const wrong = typeof field.holds === 'object' && 'many' in field.holds && field.holds.many === 'address' ? texts(value).flatMap(readAddresses).find((one) => wrongAddress(one.address)) : undefined;
  if (wrong) return `${wrong.address} is not an address`;
  if (field.holds === 'number' && !isEmpty(value) && typeof value !== 'number') return 'This is not a number';
  return undefined;
}

/** Asks for something. One column, one field under the other, and one button
 * that says what happens. */
export function Form({ fields, start = {}, does, no = 'Cancel', onSave, onCancel, onChange, starts = false, steps, children }: {
  fields: readonly Field[];
  start?: Values;
  /** The words on the button: `Make the key`, `Save`. */
  does: string;
  /** Return what is wrong, by field, to keep it open. A promise keeps the
   * button waiting. */
  onSave: (values: Values) => void | Readonly<Record<string, string>> | Promise<void | Readonly<Record<string, string>>>;
  /** The way out, where it is an answer of its own: `No`. */
  no?: string;
  onCancel?: () => void;
  onChange?: (values: Values) => void;
  /** Whether the first field has the keys right away. In a `Dialog` it does
   * without this. */
  starts?: boolean;
  /** For a long one: which fields come on which step. */
  steps?: readonly { name: string; fields: readonly string[] }[];
  /** Between the fields and the buttons, such as a sentence that says what will
   * happen. */
  children?: ReactNode;
}) {
  const [values, setValues] = useState<Values>(start);
  const [wrong, setWrong] = useState<Readonly<Record<string, string>>>({});
  const [at, setAt] = useState(0);
  const [busy, setBusy] = useState(false);
  const box = useRef<HTMLFormElement>(null);
  const step = steps?.[at];
  const last = !steps || at === steps.length - 1;
  // Only the driver knows the shape of `any`, so nobody is asked for one.
  const shown = fields.filter((one) => one.holds !== 'any' && (one.when?.(values) ?? true) && (!step || step.fields.includes(one.id)));

  useEffect(() => {
    // Not with a finger, because the keyboard would cover half of the screen.
    if (starts && matchMedia('(hover: hover)').matches) box.current?.querySelector<HTMLElement>('[data-first] :is(input, textarea)')?.focus({ preventScroll: true });
  }, []);

  const set = (id: string, value: Value) => {
    const next = { ...values, [id]: value };
    setValues(next);
    onChange?.(next);
    // Another choice can make something else right that was wrong before. And what is
    // about all of it may be about this one as well.
    const chosen = fields.some((one) => one.id === id && typeof one.holds === 'object' && 'one_of' in one.holds);
    if (chosen || wrong[id] || wrong['']) setWrong(chosen ? {} : Object.fromEntries(Object.entries(wrong).filter(([key]) => key !== id && key !== '')));
  };
  const tell = (all: Readonly<Record<string, string>>) => {
    setWrong(all);
    const first = shown.find((one) => all[one.id]);
    // What is about none of them stands below all of them, which can be out of sight.
    if (!first) requestAnimationFrame(() => box.current?.querySelector('.nb-form > [role=alert]')?.scrollIntoView({ block: 'nearest' }));
    if (first) box.current?.querySelector<HTMLElement>(`[data-field="${CSS.escape(first.id)}"] :is(input, textarea, button)`)?.focus();
  };
  const go = async () => {
    const found = Object.fromEntries(shown.flatMap((one) => {
      const why = wrongWith(one, values[one.id]);
      return why ? [[one.id, why]] : [];
    }));
    if (Object.keys(found).length > 0) return tell(found);
    if (!last) {
      setAt(at + 1);
      requestAnimationFrame(() => box.current?.querySelector<HTMLElement>('[data-field] :is(input, textarea, button)')?.focus());
      return;
    }
    setBusy(true);
    try {
      const bad = await onSave(values);
      if (bad && Object.keys(bad).length > 0) tell(bad);
    } catch (e) {
      tell({ '': e instanceof Error ? e.message : String(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <form ref={box} className="nb-form" noValidate onSubmit={(e) => { e.preventDefault(); e.stopPropagation(); if (!busy) void go(); }}>
      {step && <p className="nb-form-step"><b>{step.name}</b><span>{at + 1} of {steps?.length}</span></p>}
      <div className="nb-fields" key={at} data-step={step ? '' : undefined}>
        {shown.map((one, i) => <FieldView key={one.id} field={one} value={values[one.id] ?? one.usual} wrong={wrong[one.id]} first={i === 0} onSet={(to) => set(one.id, to)} />)}
      </div>
      {children}
      {wrong[''] && <p className="nb-field-wrong" role="alert">{wrong['']}</p>}
      <div className="nb-form-foot">
        {at > 0 ? <button type="button" className="nb-act" data-kind="button" onClick={() => setAt(at - 1)}>Back</button> : onCancel && <button type="button" className="nb-act" data-kind="button" onClick={onCancel}>{no}</button>}
        <button type="submit" className="nb-act" data-kind="button" data-main data-busy={busy || undefined} disabled={busy}>{last ? does : 'Next'}</button>
      </div>
    </form>
  );
}

function FieldView({ field, value, wrong, first, onSet }: { field: Field; value: Value | undefined; wrong: string | undefined; first: boolean; onSet: (to: Value) => void }) {
  const id = useId();
  const [seen, setSeen] = useState(false);
  if (field.holds === 'bool') return <div data-field={field.id}><Switch name={field.name} note={field.help} on={value === true} onSwitch={onSet} /></div>;
  return (
    <div className="nb-field" data-field={field.id} data-first={first || undefined} data-wrong={wrong !== undefined || undefined}>
      {field.makes
        ? <span className="nb-field-top"><label htmlFor={id}>{field.name}</label><button type="button" className="nb-act" data-kind="plain" onClick={() => { if (field.makes) onSet(field.makes.does()); setSeen(true); }}>{field.makes.label}</button></span>
        : field.puts && field.puts.length > 0
        ? <span className="nb-field-top"><label htmlFor={id}>{field.name}</label><Puts id={id} field={field} value={value} onSet={onSet} /></span>
        : <label htmlFor={id}>{field.name}</label>}
      {field.holds === 'secret' && (field.peeks || field.makes)
        ? <Peek id={id} field={field} value={value} seen={seen} onSeen={setSeen} onSet={onSet} />
        : <Input id={id} field={field} value={value} onSet={onSet} />}
      {(wrong ?? field.help) && <small role={wrong ? 'alert' : undefined}>{wrong ?? field.help}</small>}
    </div>
  );
}

/** A secret that whoever types it may look at. It hides itself when nobody looks
 * at the page. */
function Peek({ id, field, value, seen, onSeen, onSet }: { id: string; field: Field; value: Value | undefined; seen: boolean; onSeen: (seen: boolean) => void; onSet: (to: Value) => void }) {
  useUnseen(() => onSeen(false), seen);
  return (
    <span className="nb-peek">
      <input
        id={id} type={seen ? 'text' : 'password'} name={field.id} autoComplete="new-password" autoCapitalize="none" autoCorrect="off" spellCheck={false}
        value={typeof value === 'string' ? value : ''} placeholder={field.example} onChange={(e) => onSet(e.target.value)}
      />
      <button type="button" className="nb-act" data-kind="icon" aria-label={`${seen ? 'Hide' : 'Show'} ${field.name.toLowerCase()}`} aria-pressed={seen} onClick={() => onSeen(!seen)}>{seen ? <EyeOff size={16} aria-hidden /> : <Eye size={16} aria-hidden />}</button>
    </span>
  );
}

/** Lists what can be put into a text, and puts it where the cursor is. */
function Puts({ id, field, value, onSet }: { id: string; field: Field; value: Value | undefined; onSet: (to: Value) => void }) {
  const put = (text: string) => {
    const input = document.getElementById(id) as HTMLInputElement | HTMLTextAreaElement | null;
    const now = typeof value === 'string' ? value : '';
    const [from, to] = [input?.selectionStart ?? now.length, input?.selectionEnd ?? now.length];
    onSet(now.slice(0, from) + text + now.slice(to));
    // After the menu has given the focus back, so that typing goes on behind it.
    setTimeout(() => {
      input?.focus();
      input?.setSelectionRange(from + text.length, from + text.length);
    }, 60);
  };
  const acts = (field.puts ?? []).flatMap((one, i, all) => [
    ...(i > 0 && one.group !== all[i - 1]?.group ? ['-' as const] : []),
    { id: `put.${one.text}`, label: one.name, does: () => put(one.text) },
  ]);
  return <ActMenu acts={acts} on={undefined} about={field.name} label="Put in" icon={Braces} />;
}

function Input({ id, field, value, onSet }: { id: string; field: Field; value: Value | undefined; onSet: (to: Value) => void }) {
  const { holds, name, example } = field;
  const { me } = useHost();
  const { date, fromDate } = useWords();
  if (typeof holds === 'object' && 'one_of' in holds) {
    const options = holds.one_of.map((one) => ({ id: one, name: field.options?.[one]?.name ?? one, note: field.options?.[one]?.note, tint: field.options?.[one]?.tint, not: field.options?.[one]?.not }));
    const now = typeof value === 'string' ? value : null;
    // Short ones share a line. Anything else would be cut off on a phone.
    const fits = options.length <= 5 && (options.some((one) => one.note) || options.reduce((sum, one) => sum + one.name.length, 0) <= (options.length === 2 ? 36 : 30));
    return fits && !options.some((one) => one.tint) ? <OneOf label={name} options={options} value={now} onPick={onSet} /> : <PickOne label={name} options={options} value={now} clears={!field.required} onPick={onSet} />;
  }
  if (typeof holds === 'object') {
    const inner = holds.many;
    if (typeof inner === 'object' && 'one_of' in inner) {
      return <SomeOf label={name} options={inner.one_of.map((one) => ({ id: one, name: field.options?.[one]?.name ?? one, note: field.options?.[one]?.note, tint: field.options?.[one]?.tint }))} value={texts(value)} onPick={onSet} />;
    }
    if (inner === 'user') return <PickPerson label={name} people={field.people ?? [me]} value={texts(value)} several onPick={onSet} />;
    if (inner === 'address') return <Addresses id={id} label={name} value={texts(value).flatMap(readAddresses)} suggest={field.suggest} onChange={(all) => onSet(all.map(writeAddress))} />;
    if (inner === 'blob') return <Files id={id} several value={value} onSet={onSet} />;
    // Several words, one after the other.
    return <input id={id} value={texts(value).join(', ')} placeholder={example} onChange={(e) => onSet(e.target.value.split(/,\s*/))} />;
  }
  switch (holds) {
    case 'time':
      return <PickTime label={name} empty={example} value={typeof value === 'number' ? value : null} clock clears={!field.required} onPick={onSet} />;
    case 'date':
      return <PickTime label={name} empty={example} value={typeof value === 'string' ? fromDate(value) : null} clears={!field.required} onPick={(at) => onSet(at === null ? null : date(at))} />;
    case 'secret':
      // Such as a key in a file. A line would lose its line breaks.
      if (field.long) return <span className="nb-long" data-secret><textarea id={id} rows={3} autoComplete="off" autoCapitalize="none" spellCheck={false} defaultValue={typeof value === 'string' ? value : ''} placeholder={example} onChange={(e) => onSet(e.target.value)} /></span>;
      return <input id={id} type="password" name={field.id} autoComplete="new-password" defaultValue={typeof value === 'string' ? value : ''} placeholder={example} onChange={(e) => onSet(e.target.value)} />;
    case 'user':
      return <PickPerson label={name} people={field.people ?? [me]} value={texts(value)} onPick={([one]) => onSet(one ?? null)} />;
    case 'node': {
      const now = typeof value === 'string' && value ? (field.shows?.(value) ?? { name: value }) : null;
      return (
        <span className="nb-pick-field" data-clears={now && !field.required ? '' : undefined}>
          <button id={id} type="button" className="nb-pick" data-empty={now === null || undefined} onClick={() => field.pick?.(onSet)}>{now && <LeadMark lead={now} size={16} />}<span>{now?.name ?? example ?? 'Choose'}</span></button>
          {now && !field.required && <button type="button" className="nb-act nb-pick-clear" data-kind="icon" aria-label={`Clear ${name.toLowerCase()}`} onClick={() => onSet(null)}><X size={14} /></button>}
        </span>
      );
    }
    case 'blob':
      return <Files id={id} value={value} onSet={onSet} />;
    case 'number':
      return (
        <span className="nb-number">
          <input
            id={id} inputMode="decimal" defaultValue={typeof value === 'number' ? value : undefined} placeholder={example}
            onChange={(e) => {
              const text = e.target.value.trim().replace(',', '.');
              onSet(text === '' ? null : Number.isFinite(Number(text)) ? Number(text) : text);
            }}
          />
          {field.unit && <span>{field.unit}</span>}
        </span>
      );
    case 'bool':
    case 'any':
      return null;
    case 'address':
    case 'text': {
      const text = typeof value === 'string' ? value : '';
      return field.long
        ? <span className="nb-long" data-value={text}><textarea id={id} rows={3} value={text} placeholder={example} onChange={(e) => onSet(e.target.value)} /></span>
        : <input id={id} type="text" name={field.fills && field.id} autoComplete={field.fills ?? 'off'} {...(field.fills && { autoCapitalize: 'none', autoCorrect: 'off', spellCheck: false })} {...(field.fills === 'one-time-code' && { inputMode: 'numeric' as const, maxLength: 9 })} readOnly={field.locked} value={text} placeholder={example} onChange={(e) => onSet(e.target.value)} />;
    }
    default: {
      const never: never = holds;
      return never;
    }
  }
}

function Files({ id, value, several = false, onSet }: { id: string; value: Value | undefined; several?: boolean; onSet: (to: Value) => void }) {
  const input = useRef<HTMLInputElement>(null);
  const files = (Array.isArray(value) ? value : [value]).filter((one): one is File => one instanceof File);
  const add = (all: FileList | null) => {
    const next = [...(all ?? [])];
    if (next.length > 0) onSet(several ? [...files, ...next] : (next[0] ?? null));
  };
  return (
    <div className="nb-files" onDragOver={(e) => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); e.stopPropagation(); } }} onDrop={(e) => { e.preventDefault(); e.stopPropagation(); add(e.dataTransfer.files); }}>
      {files.map((one, i) => <p key={`${one.name}${i}`}><Paperclip size={15} aria-hidden /><b>{one.name}</b>{one.size > 0 && <small>{size(one.size)}</small>}<button type="button" className="nb-act" data-kind="icon" aria-label={`Leave out ${one.name}`} onClick={() => onSet(several ? files.filter((other) => other !== one) : null)}><X size={14} /></button></p>)}
      {(several || files.length === 0) && <button id={id} type="button" className="nb-pick" data-empty onClick={() => input.current?.click()}><Paperclip size={16} aria-hidden /><span>{several ? 'Add files' : 'Choose a file'}, or drop {several ? 'them' : 'it'} here</span></button>}
      <input ref={input} type="file" hidden multiple={several} onChange={(e) => { add(e.target.files); e.target.value = ''; }} />
    </div>
  );
}

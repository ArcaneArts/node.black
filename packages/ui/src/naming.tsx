import { useEffect, useRef, useState } from 'react';
import { held } from './store.ts';

interface Asked {
  id: string;
  /** Why a name cannot be used, or nothing if it can. */
  why?: ((name: string) => string | undefined) | undefined;
  onName: (name: string) => void;
  /** Called when it was left as it was. */
  onLeave?: (() => void) | undefined;
}

const asked = held<Asked | null>(null);
/** Which component is showing it: a row if there is one, or else the title. */
const rows = held<ReadonlyMap<string, number>>(new Map());

/** Lets someone type a new name right where the old one is: in its row, or in
 * the title of its page. */
export function rename(id: string, onName: (name: string) => void, options: Pick<Asked, 'why' | 'onLeave'> = {}): void {
  asked.set(() => ({ id, onName, ...options }));
}

export function useNaming(id: string | undefined, place: 'row' | 'title'): Omit<NamingProps, 'name'> | null {
  const now = asked.use();
  const mine = rows.use();
  useEffect(() => {
    if (place !== 'row' || id === undefined) return;
    const by = (step: number) => rows.set((was) => new Map(was).set(id, (was.get(id) ?? 0) + step));
    by(1);
    return () => by(-1);
  }, [id, place]);
  if (!now || now.id !== id || (place === 'title' && (mine.get(id) ?? 0) > 0)) return null;
  return {
    why: now.why,
    onDone: (name) => {
      asked.set(() => null);
      if (name === null) now.onLeave?.();
      else now.onName(name);
    },
  };
}

interface NamingProps {
  name: string;
  why?: ((name: string) => string | undefined) | undefined;
  /** Null when it was left as it was. */
  onDone: (name: string | null) => void;
}

/** A name being typed, with the reason when it cannot be used. */
export function Naming({ name: was, why, onDone }: NamingProps) {
  const [name, setName] = useState(was);
  const input = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  const wrong = name.trim() === '' ? 'It needs a name' : name.includes('/') ? 'A name cannot have a / in it' : name.trim() === was ? undefined : why?.(name.trim());
  useEffect(() => {
    const dot = was.lastIndexOf('.');
    input.current?.focus();
    input.current?.setSelectionRange(0, dot > 0 ? dot : was.length);
  }, [was]);
  const end = (to: string | null, byKey = false) => {
    if (done.current) return;
    done.current = true;
    // Back to the list, so the next key does something there.
    if (byKey) input.current?.closest<HTMLElement>('[role=treegrid], [role=listbox]')?.focus({ preventScroll: true });
    onDone(to === was ? null : to);
  };
  return (
    <span className="nb-naming" data-why={name === was ? undefined : wrong}>
      <input
        ref={input}
        value={name}
        aria-label="Name"
        aria-invalid={wrong !== undefined}
        spellCheck={false}
        autoComplete="off"
        onChange={(e) => setName(e.target.value)}
        onClick={(e) => e.stopPropagation()}
        onDoubleClick={(e) => e.stopPropagation()}
        onPointerDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter' && !wrong) end(name.trim(), true);
          if (e.key === 'Escape') end(null, true);
        }}
        onBlur={() => end(wrong ? null : name.trim())}
      />
    </span>
  );
}

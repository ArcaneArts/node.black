import { ListFilter, Search, X } from 'lucide-react';
import { Dialog as Base } from 'radix-ui';
import { type ReactNode, useEffect, useId, useMemo, useRef, useState } from 'react';
import './find.css';
import { type Action, type Acts, keySigns, offered, type Once, openMenu, pressed, type Ready, under } from './acts.tsx';
import { useHost } from './host.tsx';
import { type Lead, LeadMark } from './marks.tsx';
import { held } from './store.ts';
import type { Icon } from './types.ts';

/** One thing a search can be narrowed by. */
export interface Filter {
  id: string;
  /** `From`, `Status` */
  name: string;
  options: readonly { id: string; name: string }[];
}

/** A search field over a list, with what narrows it. Keep the text and the
 * filters with the list, so coming back finds it as it was. */
export function Find({ label, value, onFind, filters = [], on = {}, onFilter, children, icon: Shape = Search }: {
  /** `Find by name`, `Search mail` */
  label: string;
  value: string;
  onFind: (text: string) => void;
  filters?: readonly Filter[];
  /** What is chosen, by the ID of the filter. */
  on?: Readonly<Record<string, string>>;
  onFilter?: (on: Record<string, string>) => void;
  /** At the end, such as how many were found. */
  children?: ReactNode;
  /** For a field that also adds something, instead of the glass. */
  icon?: Icon;
}) {
  const chosen = filters.flatMap((filter) => {
    const option = filter.options.find((one) => one.id === on[filter.id]);
    return option ? [{ filter, option }] : [];
  });
  const without = (id: string) => Object.fromEntries(Object.entries(on).filter(([key]) => key !== id));
  const choices = (filter: Filter): Acts => filter.options.map((one): Action => ({ id: `${filter.id}.${one.id}`, label: one.name, does: () => onFilter?.({ ...on, [filter.id]: one.id }) }));
  const free = filters.filter((one) => !on[one.id]);
  return (
    <div className="nb-finds" role="search">
      <label className="nb-find" data-first>
        <Shape size={16} aria-hidden />
        <input type="search" value={value} placeholder={label} aria-label={label} spellCheck={false} autoComplete="off" enterKeyHint="search" onChange={(e) => onFind(e.target.value)} onKeyDown={(e) => { if (e.key === 'Escape' && value) { e.stopPropagation(); onFind(''); } }} />
        {value && <button type="button" className="nb-act" data-kind="icon" aria-label="Clear" onClick={() => onFind('')}><X size={14} /></button>}
      </label>
      {chosen.map(({ filter, option }) => (
        <span key={filter.id} className="nb-filter">
          <button type="button" onClick={(e) => openMenu({ at: under(e.currentTarget), about: filter.name, acts: choices(filter), on: undefined })}><small>{filter.name}</small>{option.name}</button>
          <button type="button" aria-label={`Any ${filter.name.toLowerCase()}`} onClick={() => onFilter?.(without(filter.id))}><X size={13} /></button>
        </span>
      ))}
      {free.length > 0 && (
        <button
          type="button" className="nb-act" data-kind="icon" aria-label="Filter" title="Filter"
          onClick={(e) => {
            const at = under(e.currentTarget);
            // With one filter left there is nothing to choose between.
            const [only] = free;
            if (free.length === 1 && only) openMenu({ at, about: only.name, acts: choices(only), on: undefined });
            else openMenu({ at, about: 'Filter', acts: free.map((one): Action => ({ id: one.id, label: one.name, does: () => openMenu({ at, about: one.name, acts: choices(one), on: undefined }) })), on: undefined });
          }}
        >
          <ListFilter size={17} />
        </button>
      )}
      {children && <span className="nb-finds-end">{children}</span>}
    </div>
  );
}

/** Something the command bar found. */
export interface Hit extends Lead {
  id: string;
  name: string;
  /** Where it is, or a few words around what was found. */
  note?: string | undefined;
  to: string;
}

const bar = held(false);
export const openCommandBar = (): void => bar.set(() => true);

type Line = { kind: 'hit'; hit: Hit } | { kind: 'act'; act: Ready };

/** Everything, from the keyboard: what can be done here, and anything in the
 * organization. Command+K opens it. One per app. */
export function CommandBar({ search, always = [] }: {
  search: (text: string) => readonly Hit[] | Promise<readonly Hit[]>;
  /** Actions that are there on every screen. */
  always?: readonly (Action<void> | Once)[];
}) {
  const open = bar.use();
  useEffect(() => {
    const listen = (e: KeyboardEvent) => {
      if (!pressed(e, 'Mod+K')) return;
      e.preventDefault();
      bar.set((now) => !now);
    };
    const leave = () => bar.set(() => false);
    addEventListener('keydown', listen);
    addEventListener('popstate', leave);
    return () => {
      leave();
      removeEventListener('keydown', listen);
      removeEventListener('popstate', leave);
    };
  }, []);
  return open ? <Bar search={search} always={always} onClose={() => bar.set(() => false)} /> : null;
}

const fits = (label: string, like: string) => like === '' || label.toLowerCase().split(/\s+/).some((_, i, all) => all.slice(i).join(' ').startsWith(like));

function Bar({ search, always, onClose }: { search: (text: string) => readonly Hit[] | Promise<readonly Hit[]>; always: readonly (Action<void> | Once)[]; onClose: () => void }) {
  const { go } = useHost();
  const [text, setText] = useState('');
  const [{ hits, of }, setFound] = useState<{ hits: readonly Hit[]; of: string }>({ hits: [], of: '' });
  /** Enter came before the answer did. */
  const early = useRef(false);
  const [at, setAt] = useState(0);
  const list = useId();
  const box = useRef<HTMLDivElement>(null);
  const before = useRef(document.activeElement);
  const like = text.trim().toLowerCase();
  useEffect(() => {
    let old = false;
    const of = text.trim();
    Promise.resolve(search(of)).then((all) => { if (!old) setFound({ hits: all.slice(0, 8), of }); }, () => { if (!old) setFound({ hits: [], of }); });
    return () => { old = true; };
  }, [text, search]);

  // Usually one. A list with a whole screen beside it is two.
  const fronts = useMemo(() => offered.get().slice(-2).reverse().map(({ about, all }) => ({ about, all: all.filter((one): one is Ready => one !== '-') })), []);
  const everywhere = always.map((one): Ready => ({ id: one.id ?? 'once', label: typeof one.label === 'function' ? one.label() : one.label, icon: one.icon, keys: one.keys, command: typeof one.command === 'function' ? one.command() : one.command, not: one.not?.(), on: one.on?.(), does: () => one.does() }));
  const groups: { name: string; lines: Line[] }[] = [
    { name: '', lines: like ? hits.map((hit): Line => ({ kind: 'hit', hit })) : [] },
    ...fronts.map(({ about, all }, i) => ({ name: about ? `Here, in ${about.length > 40 ? 'this' : about}` : 'Here', lines: all.filter((one) => fits(one.label, like)).slice(0, like ? 5 : i === 0 ? 8 : 4).map((act): Line => ({ kind: 'act', act })) })),
    { name: 'Everywhere', lines: everywhere.filter((one) => fits(one.label, like)).map((act): Line => ({ kind: 'act', act })) },
    { name: 'Lately', lines: like ? [] : hits.slice(0, 5).map((hit): Line => ({ kind: 'hit', hit })) },
  ].filter((one) => one.lines.length > 0);
  const lines = groups.flatMap((one) => one.lines);
  const now = lines[Math.min(at, lines.length - 1)];
  const command = now?.kind === 'act' ? (now.act.not ?? now.act.command) : now?.hit.note;

  const take = (line: Line | undefined) => {
    if (!line || (line.kind === 'act' && line.act.not !== undefined)) return;
    onClose();
    // Whatever opens next should find the page as it was.
    requestAnimationFrame(() => (line.kind === 'act' ? line.act.does() : go(line.hit.to)));
  };
  useEffect(() => {
    if (!early.current) return;
    early.current = false;
    take(lines[0]);
  }, [hits]);
  let i = -1;
  return (
    <Base.Root open onOpenChange={(to) => !to && onClose()}>
      <Base.Portal>
        <Base.Overlay className="nb-wash" data-light onClick={onClose} />
        <Base.Content className="nb-command" aria-describedby={undefined} onInteractOutside={(e) => e.preventDefault()} onCloseAutoFocus={(e) => { e.preventDefault(); if (before.current instanceof HTMLElement) before.current.focus({ preventScroll: true }); }}>
          <Base.Title className="nb-hidden">Search or do something</Base.Title>
          <label>
            <Search size={18} aria-hidden />
            <input
              autoFocus value={text} placeholder="Search, or do something" aria-label="Search, or do something" role="combobox" aria-expanded aria-controls={list} aria-activedescendant={now ? `${list}-${Math.min(at, lines.length - 1)}` : undefined} spellCheck={false} autoComplete="off"
              onChange={(e) => { setText(e.target.value); setAt(0); early.current = false; }}
              onKeyDown={(e) => {
                if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                  e.preventDefault();
                  const to = (Math.min(at, lines.length - 1) + (e.key === 'ArrowDown' ? 1 : -1) + lines.length) % Math.max(1, lines.length);
                  setAt(to);
                  requestAnimationFrame(() => box.current?.querySelector('[data-at]')?.scrollIntoView({ block: 'nearest' }));
                } else if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
                  e.preventDefault();
                  // What is shown may still be the answer to one letter less.
                  if (at === 0 && like && of !== text.trim()) early.current = true;
                  else take(now);
                }
              }}
            />
          </label>
          <div className="nb-command-list" id={list} role="listbox" aria-label="Found" ref={box}>
            {groups.map((group, place) => (
              <div key={`${place} ${group.name}`} role="group" aria-label={group.name || 'Found'}>
                {group.name && <h3>{group.name}</h3>}
                {group.lines.map((line) => {
                  i += 1;
                  const n = i;
                  const lead: Lead = line.kind === 'hit' ? line.hit : { icon: line.act.icon };
                  return (
                    <button key={line.kind === 'hit' ? line.hit.id : line.act.id} id={`${list}-${n}`} type="button" role="option" tabIndex={-1} aria-selected={line === now} data-at={line === now || undefined} disabled={line.kind === 'act' && line.act.not !== undefined} onPointerMove={() => n !== at && setAt(n)} onClick={() => take(line)}>
                      <LeadMark lead={lead} size={17} />
                      <span>{line.kind === 'hit' ? line.hit.name : line.act.label}</span>
                      {line.kind === 'hit' ? line.hit.note && <small>{line.hit.note}</small> : line.act.keys && <kbd>{keySigns(line.act.keys)}</kbd>}
                    </button>
                  );
                })}
              </div>
            ))}
            {lines.length === 0 && <p>Nothing is called "{text.trim()}"</p>}
          </div>
          <p className="nb-command-foot" aria-hidden>{command}</p>
        </Base.Content>
      </Base.Portal>
    </Base.Root>
  );
}

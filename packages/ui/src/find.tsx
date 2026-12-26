import { ListFilter, Search, X } from 'lucide-react';
import type { ReactNode } from 'react';
import './find.css';
import { type Action, type Acts, openMenu, under } from './acts.tsx';
import type { Icon } from './types.ts';

/** One thing a search can be narrowed by. */
export interface Filter {
  id: string;
  /** `From`, `Status` */
  name: string;
  options: readonly FilterOption[];
}

export interface FilterOption {
  id: string;
  name: string;
  icon?: Icon | undefined;
  /** For one that opens something to pick from, such as `Another folder`. */
  does?: (() => void) | undefined;
}

/** A search field over a list, with what narrows it. Keep the text and the
 * filters with the list, so coming back finds it as it was. */
export function Find({ label, value, onFind, onEnter, filters = [], on = {}, onFilter, children, focus = false, icon: Shape = Search }: {
  /** `Find by name`, `Search mail` */
  label: string;
  value: string;
  onFind: (text: string) => void;
  /** What Enter does, such as taking the first one that was found. */
  onEnter?: () => void;
  filters?: readonly Filter[];
  /** What is chosen, by the ID of the filter. */
  on?: Readonly<Record<string, string>>;
  onFilter?: (on: Record<string, string>) => void;
  /** At the end, such as how many were found. */
  children?: ReactNode;
  /** Somebody comes here to type. */
  focus?: boolean;
  /** For a field that also adds something, instead of the glass. */
  icon?: Icon;
}) {
  const chosen = filters.flatMap((filter) => {
    const option = filter.options.find((one) => one.id === on[filter.id]);
    return option ? [{ filter, option }] : [];
  });
  const without = (id: string) => Object.fromEntries(Object.entries(on).filter(([key]) => key !== id));
  const choices = (filter: Filter): Acts => filter.options.map((one): Action => ({ id: `${filter.id}.${one.id}`, label: one.name, icon: one.icon, does: one.does ?? (() => onFilter?.({ ...on, [filter.id]: one.id })) }));
  const free = filters.filter((one) => !on[one.id]);
  return (
    <div className="nb-finds" role="search">
      <label className="nb-find" data-first>
        <Shape size={16} aria-hidden />
        <input type="search" autoFocus={focus} value={value} placeholder={label} aria-label={label} spellCheck={false} autoComplete="off" enterKeyHint="search" onChange={(e) => onFind(e.target.value)} onKeyDown={(e) => { if (e.key === 'Escape' && value) { e.stopPropagation(); onFind(''); } if (e.key === 'Enter' && onEnter && !e.nativeEvent.isComposing) { e.preventDefault(); onEnter(); } }} />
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

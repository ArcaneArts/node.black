import { ArrowDown, ArrowUp, ChevronRight } from 'lucide-react';
import { type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import './browse.css';
import { type Acts, isOffered, More, pressIn, readyAll } from './acts.tsx';
import { dragProps, useDrops } from './drop.tsx';
import { byFinger } from './finger.ts';
import { scrollerOf, showLine, useLines, useWidthOf } from './lines.ts';
import { bare, Count, Faces, type Lead, LeadMark, Status, SyncMark, useBroken } from './marks.tsx';
import { openMenu, useMenuOn } from './menu.tsx';
import { Naming, useNaming } from './naming.tsx';
import { useSwipe } from './swipe.tsx';
import { type Pressed, useQuick, withLook } from './quick.tsx';
import type { At, Live, Sync } from './types.ts';
import { PHONE, useMedia, useWidth } from './width.ts';

/** How one thing looks in a list, whatever it is. */
export interface Thing extends Lead {
  id: string;
  name: string;
  /** What is going on with it right now, in its own column. */
  live?: Live | undefined;
  /** People who are in it right now, such as in a call. Their faces stand in a row
   * of one line. In a row of two lines `live` says it. */
  who?: readonly string[] | undefined;
  /** The second line, on a phone and in a list with `lines={2}`. */
  note?: ReactNode;
  /** How it begins, between the name and the note, with `lines={3}`. */
  start?: string | undefined;
  sync?: Sync | undefined;
  /** A large picture, for `as="pictures"`. */
  cover?: ReactNode;
  /** Things can be opened inside it, and dropped into it. */
  holds?: boolean | undefined;
  /** Out of reach right now, such as one that needs a connection. */
  dim?: boolean | undefined;
  /** Not read yet. */
  fresh?: boolean | undefined;
  /** How many are waiting in it, and whether they mean this person. */
  count?: number | undefined;
  loud?: boolean | undefined;
}

export interface Column<T> {
  id: string;
  name: string;
  of: (one: T) => ReactNode;
  /** `number` 68, `short` 104, `normal` 148, `long` as wide as there is room. */
  size?: 'number' | 'short' | 'normal' | 'long';
  /** Pressing its name sorts by it. */
  sorts?: boolean;
  /** Which columns stay when there is less room. The lowest go first. */
  matters?: number;
}

export interface Sort {
  by: string;
  down: boolean;
}

export interface BrowseProps<T> {
  /** What is in it, for someone who cannot see it. */
  label: string;
  things: readonly T[];
  draw: (one: T) => Thing;
  columns?: readonly Column<T>[];
  /** `pictures` for things people know by sight. */
  as?: 'rows' | 'pictures';
  /** Two lines for each row, for a list beside a page or where the second line
   * matters. Always so on a phone. Three where how something begins helps to
   * decide, such as mail. */
  lines?: 1 | 2 | 3;
  /** Everything that can be done to one: menu, keys and swipes. */
  acts?: Acts<T>;
  /** The same for several at once. With it, several can be marked. */
  many?: Acts<readonly T[]>;
  onOpen: (one: T) => void;
  /** With `onChoose`, one press and the arrow keys choose. Without it, this is the
   * one that is open beside the list, and a press or Enter opens another. */
  chosen?: string | null;
  onChoose?: (one: T) => void;
  /** There is a look at the chosen one beside the list, so one press chooses
   * and two open. */
  looks?: boolean;
  /** What is inside a thing that is open in place. Makes it a tree. */
  inside?: (one: T) => readonly T[] | undefined;
  open?: ReadonlySet<string>;
  onOpenInside?: (one: T, open: boolean) => void;
  sort?: Sort;
  onSort?: (to: Sort) => void;
  /** A heading above the first row of each group, such as a day. */
  group?: (one: T) => string;
  /** The IDs of actions for a finger that swipes the row that way. */
  swipe?: { left?: string; right?: string };
  /** Called when the end comes near, to bring more. */
  onEnd?: () => void;
  /** What Space shows of the chosen one: a `QuickLook`. It is in the menu as well, and
   * while it is open the arrow keys go on in here. */
  quick?: ((one: T) => ReactNode) | undefined;
}

/** `nth` tells two headings with the same words apart. */
type Line<T> = { head: string; nth: number } | { one: T; thing: Thing; level: number; place: number; of: number };
const WIDE = { number: 68, short: 104, normal: 148, long: 236 } as const;
const GAP = 14;
/** Of a heading, and of one at the top, which needs no room above it. */
const [HEAD, FIRST] = [44, 30];

/** Many things, as a list, a tree or pictures. Only what is in view is drawn,
 * so 50,000 cost the same as fifty. */
export function Browse<T>(props: BrowseProps<T>) {
  const { label, things, draw, columns = [], as = 'rows', acts: own = [], many, onOpen, chosen = null, onChoose, looks = false, inside, open, onOpenInside, sort, onSort, group, onEnd, quick } = props;
  const phone = useMedia(PHONE);
  const roomy = useWidth() === 'desktop';
  const pictures = as === 'pictures';
  const box = useRef<HTMLDivElement>(null);
  const width = useWidthOf(box, as);
  const [went, setOwn] = useState<string | null>(null);
  const at = onChoose ? chosen : (went ?? chosen);
  // What is open is shown beside the list. Keys go through the list without
  // opening everything on the way, and a menu leaves the open one marked.
  const beside = chosen !== null && !onChoose;
  useEffect(() => setOwn(null), [chosen]);
  const [marked, setMarked] = useState<ReadonlySet<string>>(new Set());
  const [menuOn, setMenuOn] = useState<string | null>(null);
  const typed = useRef({ text: '', at: 0 });
  const anchor = useRef(0);
  const tree = !phone && !pictures && inside !== undefined;

  const lines = useMemo(() => {
    const out: Line<T>[] = [];
    const heads = new Map<string, number>();
    const add = (all: readonly T[], level: number) => {
      let last: string | null = null;
      all.forEach((one, i) => {
        const head = level === 0 && !pictures ? group?.(one) : undefined;
        if (head !== undefined && head !== last) {
          const nth = heads.get(head) ?? 0;
          heads.set(head, nth + 1);
          out.push({ head, nth });
          last = head;
        }
        const thing = draw(one);
        out.push({ one, thing, level, place: i + 1, of: all.length });
        if (tree && thing.holds && open?.has(thing.id)) add(inside(one) ?? [], level + 1);
      });
    };
    add(things, 0);
    return out;
  }, [things, draw, group, tree, open, inside, pictures]);

  // How the lines are laid out.
  const three = !pictures && props.lines === 3;
  const two = !pictures && (phone || three || props.lines === 2);
  const across = pictures ? Math.max(2, Math.floor((width + 10) / 200)) : 1;
  const tile = { w: (width - 10 * (across - 1)) / across, h: ((width - 10 * (across - 1)) / across) * 0.75 };
  const height = pictures ? tile.h + 10 : (phone ? 60 : two ? 54 : 36) + (three ? 18 : 0);
  const tops = useMemo(() => {
    if (pictures || !group) return undefined;
    const out = new Float64Array(lines.length + 1);
    lines.forEach((line, i) => { out[i + 1] = (out[i] ?? 0) + (!('head' in line) ? height : i === 0 ? FIRST : HEAD); });
    return out;
  }, [lines, height, pictures, group !== undefined]);
  const topOf = (i: number): number => tops?.[i] ?? Math.floor(i / across) * height;
  const view = useLines(box, height, tops);
  const from = view.from * across;
  const shown = pictures && width === 0 ? [] : lines.slice(from, view.to * across);

  const kept = two ? [] : fitting(columns, width, lines.some((one) => 'thing' in one && one.thing.sync !== undefined));
  const hasSync = lines.some((one) => 'thing' in one && one.thing.sync !== undefined);
  const hasMenu = own.length > 0;
  const long = kept.some((one) => one.size === 'long');
  const grid = [
    `minmax(0, ${long && width <= 800 ? 1.5 : 1}fr)`,
    ...kept.map((one) => (one.size === 'long' ? (width > 800 ? 'minmax(236px, 0.62fr)' : 'minmax(0, 1fr)') : `${WIDE[one.size ?? 'normal']}px`)),
    ...(hasSync ? ['14px'] : []),
    ...(hasMenu ? [phone ? '40px' : '30px'] : []),
  ].join(' ');

  const index = lines.findIndex((one) => 'thing' in one && one.thing.id === at);
  const choose = (one: T, id: string) => {
    setOwn(id);
    onChoose?.(one);
  };
  const goTo = (to: number, step: 1 | -1 = 1) => {
    let i = Math.max(0, Math.min(lines.length - 1, to));
    // Headings are passed over.
    while (lines[i] && 'head' in (lines[i] ?? {})) i += i === 0 ? 1 : step;
    const line = lines[i];
    if (!line || 'head' in line) return;
    choose(line.one, line.thing.id);
    showLine(box.current, topOf(i), height);
    return i;
  };
  // Space looks at the chosen one, or goes through several that were chosen.
  const now = index >= 0 ? lines[index] : undefined;
  const several = marked.size > 1 && at !== null && marked.has(at) ? lines.flatMap((one, i) => ('thing' in one && marked.has(one.thing.id) ? [i] : [])) : null;
  const among = several?.indexOf(index) ?? -1;
  const stepBy = (by: 1 | -1) => {
    if (!several) {
      const to = goTo(index + by, by);
      if (to !== undefined) anchor.current = to;
      if (marked.size > 0) setMarked(new Set());
      return;
    }
    const to = several[among + by];
    if (to !== undefined) goTo(to);
  };
  const quickly = useQuick({
    id: at, shown: (quick && now && 'thing' in now && quick(now.one)) || null, step: stepBy,
    before: several ? among > 0 : index > ('head' in (lines[0] ?? {}) ? 1 : 0), after: several ? among < several.length - 1 : index < lines.length - 1,
    ...(several && { among: { at: among, of: several.length } }),
    keys: (e) => {
      if (!several) pressKey(e);
      else stepBy(e.key === 'ArrowDown' || e.key === 'ArrowRight' ? 1 : -1);
    },
    spot: () => spotOf(box.current, at),
    back: () => box.current?.closest<HTMLElement>('[tabindex]')?.focus({ preventScroll: true }),
  });
  const acts = quick ? withLook(own, (one) => {
    const { id } = draw(one);
    if (id !== at) choose(one, id);
    quickly.look();
  }, phone) : own;
  const ready = pictures ? width > 0 : true;
  useEffect(() => {
    if (ready && index >= 0) showLine(box.current, topOf(index), height);
  }, [ready]);
  useEffect(() => {
    if (onEnd && view.to * across >= lines.length - 20) onEnd();
  }, [view.to, lines.length]);

  const pickedNow = (id: string): readonly T[] => {
    if (!marked.has(id) || marked.size < 2) return [];
    return lines.flatMap((one) => ('thing' in one && marked.has(one.thing.id) ? [one.one] : []));
  };
  const menuAt = (line: Extract<Line<T>, { one: T }>, spot: At) => {
    const { id, name } = line.thing;
    const all = many ? pickedNow(id) : [];
    if (all.length === 0) {
      setMarked(new Set());
      if (!beside) choose(line.one, id);
    }
    setMenuOn(id);
    const onClose = () => setMenuOn(null);
    if (all.length > 0 && many) openMenu({ at: spot, about: `${all.length} things`, acts: many, on: all, onClose });
    else openMenu({ at: spot, about: name, acts, on: line.one, onClose });
  };
  const mark = (i: number, e: { shiftKey: boolean; metaKey: boolean; ctrlKey: boolean }): boolean => {
    const line = lines[i];
    if (!many || !line || 'head' in line || !(e.shiftKey || e.metaKey || e.ctrlKey)) return false;
    const next = new Set(marked);
    if (next.size === 0 && at) next.add(at);
    if (e.shiftKey) {
      next.clear();
      const [low, high] = [Math.min(anchor.current, i), Math.max(anchor.current, i)];
      for (const one of lines.slice(low, high + 1)) if ('thing' in one) next.add(one.thing.id);
    } else {
      if (next.has(line.thing.id)) next.delete(line.thing.id);
      else next.add(line.thing.id);
      anchor.current = i;
    }
    setMarked(next);
    choose(line.one, line.thing.id);
    return true;
  };

  /** True if it did something. */
  const pressKey = (e: Pressed & { repeat?: boolean }): boolean => {
    const line = index >= 0 ? lines[index] : undefined;
    const one = line && 'thing' in line ? line : undefined;
    const page = Math.max(1, Math.floor((box.current?.closest('[data-scroll]')?.clientHeight ?? 400) / height) - 2) * across;
    const steps: Record<string, number> = {
      ArrowDown: index + across, ArrowUp: index - across, Home: 0, End: lines.length - 1, PageDown: index + page, PageUp: index - page,
      ...(pictures ? { ArrowRight: index + 1, ArrowLeft: index - 1 } : {}),
    };
    const step = steps[e.key];
    if (step !== undefined && !e.metaKey && !e.ctrlKey && !e.altKey) {
      if (e.shiftKey && many) mark(Math.max(0, Math.min(lines.length - 1, step)), { shiftKey: true, metaKey: false, ctrlKey: false });
      else {
        const to = goTo(step, step < index ? -1 : 1);
        if (to !== undefined) anchor.current = to;
        if (marked.size > 0) setMarked(new Set());
      }
    } else if (e.key === 'ArrowRight' && one && tree && one.thing.holds) {
      if (open?.has(one.thing.id)) goTo(index + 1);
      else onOpenInside?.(one.one, true);
    } else if (e.key === 'ArrowLeft' && one && tree) {
      if (open?.has(one.thing.id)) onOpenInside?.(one.one, false);
      else goTo(lines.findLastIndex((up, i) => i < index && 'thing' in up && up.level < one.level));
    } else if (e.key === 'Enter' && one) onOpen(one.one);
    else if (e.key === 'Escape' && marked.size > 0) setMarked(new Set());
    else if (many && e.key === 'a' && (e.metaKey || e.ctrlKey)) setMarked(new Set(lines.flatMap((all) => ('thing' in all ? [all.thing.id] : []))));
    else if ((e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) && one) {
      const spot = box.current?.querySelector(`[data-id="${CSS.escape(one.thing.id)}"]`)?.getBoundingClientRect();
      menuAt(one, { x: (spot?.left ?? 200) + 40, y: Math.min(spot?.bottom ?? 200, (spot?.top ?? 200) + 40) });
    } else if (e.key === ' ' && quick && !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey) {
      // In the middle of a name it is a letter.
      const text = performance.now() - typed.current.at < 800 ? `${typed.current.text} ` : ' ';
      const hit = text === ' ' ? -1 : lines.findIndex((all) => 'thing' in all && all.thing.name.toLowerCase().startsWith(text));
      if (hit >= 0) {
        typed.current = { text, at: performance.now() };
        goTo(hit);
      } else if (one && !e.repeat) quickly.look();
    } else if (one && (many && marked.size > 1 ? pressIn(e, many, pickedNow(one.thing.id)) : pressIn(e, acts, one.one))) {
      setMarked(new Set());
    } else if (e.key.length === 1 && e.key !== '/' && e.key !== ' ' && !e.metaKey && !e.ctrlKey && !e.altKey) {
      const now = performance.now();
      const before = now - typed.current.at < 800 ? typed.current.text : '';
      // A letter that does something on this screen does that, wherever the focus
      // is. In the middle of a name it is a letter.
      if (before === '' && isOffered(e)) return false;
      typed.current = { text: before + e.key.toLowerCase(), at: now };
      const hit = lines.findIndex((all) => 'thing' in all && all.thing.name.toLowerCase().startsWith(typed.current.text));
      if (hit >= 0) goTo(hit);
    } else return false;
    return true;
  };
  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget || !pressKey(e)) return;
    e.preventDefault();
    e.stopPropagation();
  };

  const press = (line: Extract<Line<T>, { one: T }>, i: number, e: MouseEvent) => {
    if (mark(i, e)) return;
    if (marked.size > 0) setMarked(new Set());
    anchor.current = i;
    choose(line.one, line.thing.id);
    if (byFinger() || !looks || !roomy) onOpen(line.one);
  };

  const shared = { acts, phone, two, three, kept, grid, hasSync, hasMenu, tree, looks: looks && roomy, swipe: props.swipe, onOpen, onOpenInside };
  const cell = (line: Line<T>, i: number) => {
    if ('head' in line) return <h2 key={`head-${line.head}-${line.nth}`} className="nb-browse-head" style={{ top: topOf(i), height: i === 0 ? FIRST : HEAD }}>{line.head}</h2>;
    const { id } = line.thing;
    const state = { chosen: at === id, marked: marked.has(id), menu: menuOn === id, open: open?.has(id) ?? false };
    const does = { onPress: (e: MouseEvent) => press(line, i, e), onMenu: (spot: At) => menuAt(line, spot), ids: () => (marked.has(id) ? [...marked] : [id]) };
    return pictures
      ? <Tile key={id} {...shared} {...state} {...does} line={line} place={{ width: tile.w, height: tile.h, top: Math.floor(i / across) * height, left: (i % across) * (tile.w + 10) }} />
      : <RowOf key={id} {...shared} {...state} {...does} line={line} top={topOf(i)} height={height} index={i} />;
  };
  const activeId = index >= 0 && at !== null ? `nb-${at}` : undefined;

  if (pictures) {
    return (
      <div ref={box} className="nb-grid" role="listbox" aria-label={label} aria-multiselectable={many ? true : undefined} aria-activedescendant={activeId} tabIndex={0} style={{ height: Math.ceil(lines.length / across) * height }} onKeyDown={keys}>
        {shown.map((line, i) => cell(line, from + i))}
      </div>
    );
  }
  return (
    <div
      className="nb-browse"
      role="treegrid"
      aria-label={label}
      aria-rowcount={lines.length + 1}
      aria-multiselectable={many ? true : undefined}
      aria-activedescendant={activeId}
      tabIndex={0}
      onKeyDown={keys}
      onBlur={() => beside && !quickly.isOpen() && setOwn(null)}
      onFocus={(e) => e.target === e.currentTarget && index === -1 && e.currentTarget.matches(':focus-visible') && goTo(0)}
    >
      {!two && columns.length > 0 && (
        <div className="nb-columns" role="row" style={{ gridTemplateColumns: grid }}>
          {[{ id: 'name', name: 'Name', sorts: onSort !== undefined, size: undefined }, ...kept].map((column) => {
            const on = sort?.by === column.id;
            const Arrow = sort?.down ? ArrowDown : ArrowUp;
            return (
              <span key={column.id} role="columnheader" data-size={column.size} data-name={column.id === 'name' || undefined} data-tree={tree || undefined} aria-sort={on ? (sort.down ? 'descending' : 'ascending') : undefined}>
                {column.sorts && onSort
                  ? <button type="button" onClick={() => onSort({ by: column.id, down: on ? !sort.down : column.id !== 'name' })}>{column.name}{on && <Arrow size={12} aria-hidden />}</button>
                  : column.name}
              </span>
            );
          })}
          {hasSync && <span role="columnheader" aria-label="Where it is" />}
          {hasMenu && <span role="columnheader" aria-label="More" />}
        </div>
      )}
      <div ref={box} className="nb-rows" role="rowgroup" style={{ height: topOf(lines.length) }}>
        {shown.map((line, i) => cell(line, from + i))}
      </div>
    </div>
  );
}

/** Where a row is, if all of it is in sight. */
function spotOf(box: HTMLElement | null, id: string | null): DOMRect | null {
  const row = id === null ? null : box?.querySelector(`[data-id="${CSS.escape(id)}"]`)?.getBoundingClientRect();
  const outer = scrollerOf(box)?.getBoundingClientRect();
  return row && (!outer || (row.bottom > outer.top && row.top < outer.bottom)) ? row : null;
}

/** The columns there is room for, in their own order. */
function fitting<T>(columns: readonly Column<T>[], width: number, sync: boolean): readonly Column<T>[] {
  if (width === 0) return columns;
  let left = width - 230 - (sync ? 14 + GAP : 0) - (30 + GAP);
  const weight = (one: Column<T>, i: number) => one.matters ?? columns.length - i;
  const keep = new Set<string>();
  for (const { one } of columns.map((one, i) => ({ one, w: weight(one, i) })).sort((a, b) => b.w - a.w)) {
    const need = (one.size === 'long' ? 170 : WIDE[one.size ?? 'normal']) + GAP;
    if (left < need) break;
    left -= need;
    keep.add(one.id);
  }
  return columns.filter((one) => keep.has(one.id));
}

interface CellProps<T> {
  line: Extract<Line<T>, { one: T }>;
  acts: Acts<T>;
  chosen: boolean;
  marked: boolean;
  menu: boolean;
  open: boolean;
  looks: boolean;
  onPress: (e: MouseEvent) => void;
  onMenu: (at: At) => void;
  ids: () => readonly string[];
  onOpen: (one: T) => void;
}

interface RowProps<T> extends CellProps<T> {
  top: number;
  height: number;
  index: number;
  phone: boolean;
  two: boolean;
  three: boolean;
  tree: boolean;
  kept: readonly Column<T>[];
  grid: string;
  hasSync: boolean;
  hasMenu: boolean;
  swipe: BrowseProps<T>['swipe'];
  onOpenInside: BrowseProps<T>['onOpenInside'];
}

function RowOf<T>({ line, acts, chosen, marked, menu, open, looks, onPress, onMenu, ids, onOpen, top, height, index, phone, two, three, tree, kept, grid, hasSync, hasMenu, swipe, onOpenInside }: RowProps<T>) {
  const { one, thing, level } = line;
  const drops = useDrops();
  const naming = useNaming(thing.id, 'row');
  const { ended, on, stop } = useMenuOn(readyAll(acts, one).length > 0 ? onMenu : undefined);
  const swiped = useSwipe(phone ? swipe : undefined, acts, one, stop);
  const holds = thing.holds === true;
  const style = { top, height, gridTemplateColumns: grid, '--level': level };
  return (
    <>
      {swiped.behind && <div className="nb-swipe" style={{ top, height }} data-side={swiped.behind.side} data-far={swiped.behind.far || undefined} aria-hidden>{swiped.behind.icon}<span>{swiped.behind.label}</span></div>}
      <div
        id={`nb-${thing.id}`}
        className="nb-browse-row"
        role="row"
        data-id={thing.id}
        data-two={two || undefined}
        data-dim={thing.dim || undefined}
        data-fresh={thing.fresh || undefined}
        data-menu={menu || undefined}
        data-marked={marked || undefined}
        data-target={drops.target === thing.id || undefined}
        data-drop={holds ? thing.id : undefined}
        aria-level={level + 1}
        aria-posinset={line.place}
        aria-setsize={line.of}
        aria-rowindex={index + 2}
        aria-selected={chosen || marked}
        aria-expanded={tree && holds ? open : undefined}
        style={{ ...style, ...swiped.style }}
        {...(naming ? {} : dragProps(drops, ids))}
        {...on}
        {...swiped.on(on)}
        onClick={(e) => !ended() && !swiped.ended() && onPress(e)}
        onDoubleClick={() => looks && onOpen(one)}
      >
        <span className="nb-browse-name" role="gridcell">
          {tree && (holds ? (
            <button type="button" className="nb-turn" tabIndex={-1} aria-label={open ? 'Close' : 'Look inside'} data-open={open} onClick={(e) => { e.stopPropagation(); onOpenInside?.(one, !open); }} onDoubleClick={(e) => e.stopPropagation()}>
              <ChevronRight size={14} />
            </button>
          ) : <span className="nb-turn" />)}
          <LeadMark lead={thing} size={phone ? 24 : two ? 24 : 18} />
          {naming ? <Naming name={thing.name} {...naming} /> : (
            <span className="nb-browse-label">
              <b title={thing.name.length > 40 ? thing.name : undefined}>{thing.name}</b>
              {three && <small>{thing.start}</small>}
              {two && <small>{thing.live ? <Status live={thing.live} /> : thing.note}</small>}
            </span>
          )}
          {!two && thing.who && <Faces who={thing.who} here={thing.who} size="small" />}
          {thing.count !== undefined && <Count of={thing.count} loud={thing.loud ?? false} />}
        </span>
        {kept.map((column) => <span key={column.id} role="gridcell" data-size={column.size}>{column.of(one)}</span>)}
        {hasSync && <span role="gridcell" className="nb-browse-sync">{thing.sync && <SyncMark sync={thing.sync} progress={thing.live?.tone === 'moving' ? thing.live.progress : undefined} />}</span>}
        {hasMenu && <span role="gridcell" className="nb-browse-more" onClick={(e) => e.stopPropagation()}><More about={thing.name} onPress={onMenu} /></span>}
      </div>
    </>
  );
}

function Tile<T>({ line, acts, chosen, marked, menu, looks, onPress, onMenu, ids, onOpen, place }: CellProps<T> & { place: { width: number; height: number; top: number; left: number } }) {
  const { one, thing } = line;
  const drops = useDrops();
  const has = readyAll(acts, one).length > 0;
  const { ended, on } = useMenuOn(has ? onMenu : undefined);
  const [broken, onError] = useBroken(thing.cover);
  return (
    <div
      id={`nb-${thing.id}`}
      className="nb-tile"
      role="option"
      aria-label={thing.name}
      aria-selected={chosen || marked}
      aria-posinset={line.place}
      aria-setsize={line.of}
      data-id={thing.id}
      data-dim={thing.dim || undefined}
      data-menu={menu || undefined}
      data-marked={marked || undefined}
      data-target={drops.target === thing.id || undefined}
      data-drop={thing.holds ? thing.id : undefined}
      data-plain={thing.cover === undefined || broken || undefined}
      style={place}
      {...dragProps(drops, ids)}
      {...on}
      onClick={(e) => !ended() && onPress(e)}
      onDoubleClick={() => looks && onOpen(one)}
    >
      <span className="nb-tile-cover">{broken ? <LeadMark lead={bare(thing)} size={36} /> : typeof thing.cover === 'string' ? <img src={thing.cover} alt="" loading="lazy" draggable={false} onError={onError} /> : (thing.cover ?? <LeadMark lead={thing} size={36} />)}</span>
      <span className="nb-tile-caption"><b>{thing.name}</b>{thing.sync && <SyncMark sync={thing.sync} progress={thing.live?.tone === 'moving' ? thing.live.progress : undefined} />}</span>
      {has && <span className="nb-tile-more" onClick={(e) => e.stopPropagation()}><More about={thing.name} onPress={onMenu} /></span>}
    </div>
  );
}

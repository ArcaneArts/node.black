import { ArrowDown, ArrowUp, ChevronRight, CircleAlert, Diamond, Ellipsis } from 'lucide-react';
import { type KeyboardEvent, type ReactNode, type RefObject, useEffect, useRef, useState } from 'react';
import type { Item, Live } from '../../data/types.ts';
import { ago, size } from '../../data/time.ts';
import { user } from '../../data/people.ts';
import { bytesOf, edit, inside, opensAsFolder } from '../../shared/store.ts';
import { KindIcon, Where } from '../../shared/marks.tsx';
import { type At, useHold } from '../../shared/menu.tsx';
import { useMedia } from '../../shared/media.ts';
import { grows } from '../../shared/router.ts';
import { news, type Row, type Sort, type SortBy } from './rows.ts';
import { showLine, useLines } from './view.ts';

/** What is happening, in words, with a shape as well as a color. */
export function LiveText({ live, from }: { live: Live; from?: Item | undefined }) {
  return (
    <span className={`live ${live.tone}`}>
      {live.tone === 'trouble' && <CircleAlert size={14} aria-hidden />}
      {live.tone === 'attention' && <Diamond size={12} aria-hidden />}
      <span>{from ? `${from.name}: ${live.text}` : live.text}</span>
    </span>
  );
}

export interface ListProps {
  rows: Row[];
  open: ReadonlySet<string>;
  picked: string | null;
  menuOn: string | null;
  naming: string | null;
  target: string | null;
  offline: boolean;
  sort: Sort;
  scroller: RefObject<HTMLDivElement | null>;
  onSort: (by: SortBy) => void;
  onPick: (id: string) => void;
  onOpen: (item: Item) => void;
  onExpand: (id: string, open: boolean) => void;
  onMenu: (item: Item, at: At) => void;
  onNamed: (item: Item, name: string | null) => void;
  onRename: (item: Item) => void;
  onRemove: (item: Item) => void;
}

/** The tree as a list. Only the rows in view are drawn, so 50,000 files cost
 * the same as fifty. */
export function List(props: ListProps) {
  const { rows, open, picked, scroller, onPick, onOpen, onExpand, onMenu, onRename, onRemove } = props;
  const box = useRef<HTMLDivElement>(null);
  const phone = useMedia('(max-width: 699px)');
  const height = phone ? 60 : 36;
  const view = useLines(scroller, box, height);
  const typed = useRef({ text: '', at: 0 });

  const at = rows.findIndex((row) => row.item.id === picked);

  const pickAt = (index: number) => {
    const to = Math.max(0, Math.min(rows.length - 1, index));
    const row = rows[to];
    if (!row) return;
    onPick(row.item.id);
    showLine(scroller.current, box.current, to, height);
  };

  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget) return;
    const row = rows[at];
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? 400) / height) - 3);
    const steps: Record<string, number> = {
      ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: rows.length - 1, PageDown: at + page, PageUp: at - page,
    };
    const step = steps[e.key];
    if (step !== undefined) pickAt(step);
    else if (e.key === 'ArrowRight' && row && opensAsFolder(row.item) && !row.item.closed) {
      if (open.has(row.item.id)) pickAt(at + 1);
      else onExpand(row.item.id, true);
    } else if (e.key === 'ArrowLeft' && row) {
      if (open.has(row.item.id)) onExpand(row.item.id, false);
      else pickAt(rows.findLastIndex((one, i) => i < at && one.level < row.level));
    } else if (e.key === 'Enter' && row) onOpen(row.item);
    else if (e.key === 'F2' && row) onRename(row.item);
    else if ((e.key === 'Backspace' || e.key === 'Delete') && row) {
      onRemove(row.item);
      pickAt(at + 1);
    } else if ((e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) && row) {
      const spot = box.current?.querySelector(`#row-${CSS.escape(row.item.id)} .name`)?.getBoundingClientRect();
      onMenu(row.item, { x: (spot?.left ?? 200) + 24, y: spot?.bottom ?? 200 });
    } else if (e.key.length === 1 && e.key !== '/' && e.key !== ' ' && !e.metaKey && !e.ctrlKey && !e.altKey) {
      const now = performance.now();
      typed.current = { text: (now - typed.current.at < 800 ? typed.current.text : '') + e.key.toLowerCase(), at: now };
      const hit = rows.findIndex((one) => one.item.name.toLowerCase().startsWith(typed.current.text));
      if (hit >= 0) pickAt(hit);
    } else return;
    e.preventDefault();
  };

  const head = (by: SortBy, label: string, className: string) => {
    const on = props.sort.by === by;
    const Arrow = props.sort.down ? ArrowDown : ArrowUp;
    return (
      <span role="columnheader" aria-sort={on ? (props.sort.down ? 'descending' : 'ascending') : 'none'} className={className}>
        <button type="button" onClick={() => props.onSort(by)}>{label}{on && <Arrow size={12} aria-hidden />}</button>
      </span>
    );
  };

  return (
    <div
      className="list"
      role="treegrid"
      aria-label="Contents"
      aria-rowcount={rows.length + 1}
      aria-activedescendant={at >= 0 ? `row-${picked}` : undefined}
      tabIndex={0}
      onKeyDown={keys}
      onFocus={(e) => e.target === e.currentTarget && at === -1 && e.currentTarget.matches(':focus-visible') && pickAt(0)}
    >
      <div className="head" role="row">
        {head('name', 'Name', 'name')}
        <span role="columnheader" className="now">Right now</span>
        {head('at', 'Changed', 'changed')}
        {head('bytes', 'Size', 'bytes')}
        <span role="columnheader" className="where-cell" aria-label="Where it is" />
        <span role="columnheader" className="more-cell" aria-label="More" />
      </div>
      <div ref={box} className="rows" role="rowgroup" style={{ height: height * rows.length }}>
        {rows.slice(view.from, view.to).map((row, i) => (
          <RowView key={row.item.id} row={row} index={view.from + i} {...props} />
        ))}
      </div>
    </div>
  );
}

function RowView({ row, index, picked, open, menuOn, naming, target, offline, onPick, onOpen, onExpand, onMenu, onNamed }: ListProps & { row: Row; index: number }) {
  const { item, level } = row;
  const folder = opensAsFolder(item);
  const expanded = open.has(item.id);
  const { ended, ...hold } = useHold((at) => onMenu(item, at));
  const said = expanded ? undefined : news(item);
  const live = said && offlineLive(said.live, offline);
  const unreachable = offline && item.sync === 'online';
  const progress = said?.live.tone === 'moving' && !offline ? said.live.progress : undefined;

  return (
    <div
      id={`row-${item.id}`}
      className={`row${item.closed || unreachable ? ' dim' : ''}`}
      role="row"
      aria-level={level + 1}
      aria-posinset={row.place}
      aria-setsize={row.of}
      aria-rowindex={index + 2}
      aria-selected={picked === item.id}
      aria-expanded={folder && !item.closed ? expanded : undefined}
      data-menu={menuOn === item.id || undefined}
      data-target={target === item.id || undefined}
      data-drop={folder && !item.closed ? item.id : undefined}
      style={{ top: `calc(var(--row) * ${index})`, '--level': level }}
      {...hold}
      onClick={(e) => {
        if (ended()) return;
        const finger = e.nativeEvent instanceof PointerEvent && e.nativeEvent.pointerType !== 'mouse';
        onPick(item.id);
        if (finger || !matchMedia('(min-width: 1080px)').matches) onOpen(item);
      }}
      onDoubleClick={() => onOpen(item)}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
        onMenu(item, { x: e.clientX, y: e.clientY });
      }}
    >
      <span className="name" role="gridcell">
        {folder && !item.closed ? (
          <button
            type="button"
            className="turn"
            tabIndex={-1}
            aria-label={expanded ? 'Close' : 'Look inside'}
            data-open={expanded}
            onClick={(e) => { e.stopPropagation(); onExpand(item.id, !expanded); }}
            onDoubleClick={(e) => e.stopPropagation()}
          >
            <ChevronRight size={14} />
          </button>
        ) : <span className="turn" />}
        <KindIcon item={item} />
        {naming === item.id ? <Naming item={item} onDone={(name) => onNamed(item, name)} /> : (
          <span className="label">
            <b style={grows(item.id)} title={item.name.length > 40 ? item.name : undefined}>{item.name}</b>
            <small>{under(item, live, said?.from)}</small>
          </span>
        )}
      </span>
      <span className="now" role="gridcell">
        {item.closed ? <span className="live quiet">No access</span> : live && <LiveText live={live} from={said?.from} />}
      </span>
      <span className="changed" role="gridcell">{item.closed ? '' : `${user(item.by).name}, ${ago(item.at)}`}</span>
      <span className="bytes" role="gridcell">{item.closed ? '' : sizeOf(item)}</span>
      <span className="where-cell" role="gridcell">{!item.closed && <Where sync={item.sync} progress={progress} />}</span>
      <span className="more-cell" role="gridcell">
        <button
          type="button"
          className="icon more"
          tabIndex={picked === item.id ? 0 : -1}
          aria-label={`More for ${item.name.slice(0, 60)}`}
          onClick={(e) => {
            e.stopPropagation();
            const spot = e.currentTarget.getBoundingClientRect();
            onPick(item.id);
            onMenu(item, { x: spot.left, y: spot.bottom });
          }}
          onDoubleClick={(e) => e.stopPropagation()}
        >
          <Ellipsis size={16} />
        </button>
      </span>
    </div>
  );
}

/** The second line on a phone, where there are no columns. */
function under(item: Item, live: Live | undefined, from: Item | undefined): ReactNode {
  if (item.closed) return 'No access';
  if (live) return <LiveText live={live} from={from} />;
  return `${user(item.by).name}, ${ago(item.at)} · ${sizeOf(item)}`;
}

function sizeOf(item: Item): string {
  const bytes = bytesOf(item);
  return item.kind === 'folder' && bytes === 0 ? 'Empty' : size(bytes);
}

/** Without a connection, nobody knows what others are doing. */
export function offlineLive(live: Live, offline: boolean): Live | undefined {
  if (!offline) return live;
  if (live.tone === 'moving') return { tone: 'attention', text: 'Waiting to send' };
  return live.person ? undefined : live;
}

function Naming({ item, onDone }: { item: Item; onDone: (name: string | null) => void }) {
  const [name, setName] = useState(item.name);
  const input = useRef<HTMLInputElement>(null);
  const taken = inside(item.parent ?? 'root').some((one) => one.id !== item.id && one.name === name.trim());
  const why = taken ? 'That name is taken here' : name.includes('/') ? 'A name cannot have a / in it' : name.trim() ? null : 'It needs a name';
  useEffect(() => {
    const dot = item.name.lastIndexOf('.');
    input.current?.focus();
    input.current?.setSelectionRange(0, dot > 0 ? dot : item.name.length);
  }, [item.name]);
  return (
    <span className="naming" data-why={name === item.name ? undefined : (why ?? undefined)}>
      <input
        ref={input}
        value={name}
        aria-label="Name"
        aria-invalid={why !== null}
        spellCheck={false}
        onChange={(e) => setName(e.target.value)}
        onClick={(e) => e.stopPropagation()}
        onDoubleClick={(e) => e.stopPropagation()}
        onPointerDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter' && !why) onDone(name.trim());
          if (e.key === 'Escape') onDone(null);
        }}
        onBlur={() => onDone(why ? null : name.trim())}
      />
    </span>
  );
}

export function rename(item: Item, name: string) {
  edit(item.id, { name });
}


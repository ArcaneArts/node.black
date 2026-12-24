import { Ellipsis } from 'lucide-react';
import { type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Art } from '../../shared/art.tsx';
import { KindIcon, Where } from '../../shared/marks.tsx';
import { useHold } from '../../shared/menu.tsx';
import { grows, growsPicture } from '../../shared/router.ts';
import type { ListProps } from './list.tsx';
import type { Row } from './rows.ts';
import { showLine, useLines } from './view.ts';

const GAP = 10;

/** Pictures, for folders where people look and do not read. Draws only the
 * lines in view, like the list. */
export function Grid(props: ListProps) {
  const { rows, picked, scroller, onPick, onOpen, onMenu, onRename, onRemove } = props;
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const size = new ResizeObserver(() => setWidth(el.clientWidth));
    size.observe(el);
    setWidth(el.clientWidth);
    return () => size.disconnect();
  }, []);
  const across = Math.max(2, Math.floor((width + GAP) / (190 + GAP)));
  const tile = { w: (width - GAP * (across - 1)) / across, h: ((width - GAP * (across - 1)) / across) * 0.75 };
  const line = tile.h + GAP;
  const view = useLines(scroller, box, line);
  const at = rows.findIndex((row) => row.item.id === picked);
  const ready = width > 0;
  useEffect(() => {
    if (ready && at >= 0) showLine(scroller.current, box.current, Math.floor(at / across), line);
  }, [ready]);

  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget) return;
    const page = across * Math.max(1, Math.floor((scroller.current?.clientHeight ?? 400) / line) - 1);
    const steps: Record<string, number> = {
      ArrowRight: at + 1, ArrowLeft: at - 1, ArrowDown: at + across, ArrowUp: at - across,
      Home: 0, End: rows.length - 1, PageDown: at + page, PageUp: at - page,
    };
    const step = steps[e.key];
    const item = rows[at]?.item;
    if (step !== undefined) {
      const to = Math.max(0, Math.min(rows.length - 1, step));
      const row = rows[to];
      if (row) onPick(row.item.id);
      showLine(scroller.current, box.current, Math.floor(to / across), line);
    } else if (e.key === 'Enter' && item) onOpen(item);
    else if (e.key === 'F2' && item) onRename(item);
    else if ((e.key === 'Backspace' || e.key === 'Delete') && item) onRemove(item);
    else if ((e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) && item) {
      const spot = document.getElementById(`tile-${item.id}`)?.getBoundingClientRect();
      onMenu(item, { x: (spot?.left ?? 200) + 16, y: (spot?.top ?? 200) + 40 });
    } else return;
    e.preventDefault();
  };

  const first = view.from * across;
  return (
    <div
      ref={box}
      className="grid"
      role="listbox"
      aria-label="Contents"
      aria-activedescendant={at >= 0 ? `tile-${picked}` : undefined}
      tabIndex={0}
      style={{ height: Math.ceil(rows.length / across) * line }}
      onKeyDown={keys}
    >
      {width > 0 && rows.slice(first, view.to * across).map((row, i) => {
        const index = first + i;
        const place = {
          width: tile.w, height: tile.h, top: Math.floor(index / across) * line, left: (index % across) * (tile.w + GAP),
        };
        return <Tile key={row.item.id} row={row} index={index} place={place} {...props} />;
      })}
    </div>
  );
}

type TileProps = ListProps & { row: Row; index: number; place: { width: number; height: number; top: number; left: number } };

function Tile({ row: { item }, index, place, rows, picked, menuOn, offline, onPick, onOpen, onMenu }: TileProps) {
  const { ended, ...hold } = useHold((at) => onMenu(item, at));
  return (
    <div
      id={`tile-${item.id}`}
      className={`tile${offline && item.sync === 'online' ? ' dim' : ''}`}
      role="option"
      aria-label={item.name}
      aria-selected={picked === item.id}
      aria-posinset={index + 1}
      aria-setsize={rows.length}
      data-menu={menuOn === item.id || undefined}
      style={place}
      {...hold}
      onClick={(e) => {
        if (ended()) return;
        const finger = e.nativeEvent instanceof PointerEvent && e.nativeEvent.pointerType !== 'mouse';
        onPick(item.id);
        if (finger || !matchMedia('(min-width: 1080px)').matches) onOpen(item);
      }}
      onDoubleClick={() => onOpen(item)}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); onMenu(item, { x: e.clientX, y: e.clientY }); }}
    >
      {item.kind === 'picture' ? <Art seed={item.seed} style={growsPicture(item.id)} /> : <span className="blank"><KindIcon item={item} size={36} /></span>}
      <span className="caption"><b style={grows(item.id)}>{item.name}</b><Where sync={item.sync} /></span>
      <button
        type="button"
        className="icon more"
        tabIndex={picked === item.id ? 0 : -1}
        aria-label={`More for ${item.name.slice(0, 60)}`}
        onClick={(e) => {
          e.stopPropagation();
          const spot = e.currentTarget.getBoundingClientRect();
          onMenu(item, { x: spot.left, y: spot.bottom });
        }}
        onDoubleClick={(e) => e.stopPropagation()}
      >
        <Ellipsis size={16} />
      </button>
    </div>
  );
}

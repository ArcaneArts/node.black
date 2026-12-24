import { createContext, type DragEvent, type ReactNode, useContext, useMemo, useRef, useState } from 'react';
import './drop.css';

interface Drops {
  /** The ID of the row files would go into. */
  target: string | null;
  /** IDs being dragged inside the page. */
  start: (ids: readonly string[]) => void;
  end: () => void;
  moves: boolean;
}
const Context = createContext<Drops>({ target: null, start: () => {}, end: () => {}, moves: false });
export const useDrops = (): Drops => useContext(Context);

const INSIDE = 'application/x-node-black';

/** Takes files dropped anywhere on it, and things dragged from a `Browse`
 * inside it. Rows that can hold something light up by themselves. */
export function DropArea({ onFiles, onMove, may, says = () => 'Drop to add', children }: {
  /** `into` is the ID of the row they were dropped on, or null for the page. */
  onFiles?: (files: File[], into: string | null) => void;
  onMove?: (ids: readonly string[], into: string) => void;
  /** False for a row that cannot take what is being dragged. */
  may?: (into: string, ids: readonly string[]) => boolean;
  /** What will happen: `Drop to add to /projects`. */
  says?: (into: string | null, moving: number) => string;
  children: ReactNode;
}) {
  const [over, setOver] = useState<{ into: string | null } | null>(null);
  const dragged = useRef<readonly string[]>([]);
  const isMoving = (e: DragEvent) => e.dataTransfer.types.includes(INSIDE) || dragged.current.length > 0;

  const look = (e: DragEvent) => {
    const moving = isMoving(e);
    if (moving ? !onMove : !onFiles || !e.dataTransfer.types.includes('Files')) return;
    const into = e.target instanceof Element ? (e.target.closest('[data-drop]')?.getAttribute('data-drop') ?? null) : null;
    const allowed = moving ? into !== null && !dragged.current.includes(into) && (may?.(into, dragged.current) ?? true) : into === null || (may?.(into, []) ?? true);
    if (!allowed) return moving ? setOver(null) : undefined;
    e.preventDefault();
    e.stopPropagation();
    if (e.dataTransfer) e.dataTransfer.dropEffect = moving ? 'move' : 'copy';
    setOver((was) => (was && was.into === into ? was : { into }));
  };
  const drops = useMemo<Drops>(() => ({
    target: over?.into ?? null,
    start: (ids) => { dragged.current = ids; },
    end: () => { dragged.current = []; setOver(null); },
    moves: onMove !== undefined,
  }), [over, onMove !== undefined]);

  return (
    <div
      className="nb-drop"
      onDragEnter={look}
      onDragOver={look}
      onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget instanceof Node ? e.relatedTarget : null) && setOver(null)}
      onDrop={(e) => {
        if (!over) return;
        e.preventDefault();
        e.stopPropagation();
        if (dragged.current.length > 0) {
          if (over.into !== null) onMove?.(dragged.current, over.into);
        } else onFiles?.([...e.dataTransfer.files], over.into);
        dragged.current = [];
        setOver(null);
      }}
    >
      <Context value={drops}>{children}</Context>
      {over && <div className="nb-drop-note nb-glass" role="status">{says(over.into, dragged.current.length)}</div>}
    </div>
  );
}

/** What a row that is dragged needs. */
export function dragProps(drops: Drops, ids: () => readonly string[]) {
  return drops.moves ? {
    draggable: true,
    onDragStart: (e: DragEvent) => {
      const all = ids();
      e.dataTransfer.setData(INSIDE, JSON.stringify(all));
      e.dataTransfer.effectAllowed = 'move';
      drops.start(all);
    },
    onDragEnd: drops.end,
  } : {};
}

// What a search found: a few lines for each thing, with the words marked.

import { type ReactNode, useEffect, useRef, useState } from 'react';
import './found.css';
import { type Acts, More, readyAll } from './acts.tsx';
import { useLink } from './host.tsx';
import { scrollerOf } from './lines.ts';
import { Ago, type Lead, LeadMark, Marked, type Marks } from './marks.tsx';
import { openMenu, useMenuOn } from './menu.tsx';
import { useQuickRows, withLook } from './quick.tsx';
import type { At } from './types.ts';
import { useWidth } from './width.ts';

/** One thing that was found. */
export interface FoundLine extends Lead {
  id: string;
  name: string;
  /** Where the words are in the name. */
  marks?: Marks | undefined;
  /** What it says around the words, and where they are in that. */
  text?: string | undefined;
  textMarks?: Marks | undefined;
  /** Who it is from, where it is, and on which page: `Sam · projects / api`. */
  where?: ReactNode;
  at?: number | undefined;
  to: string;
}

const PLACE = ['data-id', '.nb-found-main'] as const;

/** The results of a search. The arrow down in a search field above goes into the
 * list, and the arrow up at the first one goes back. */
export function Found<L extends FoundLine>({ label, lines, acts: own = [], chosen, onOpen, onEnd, quick }: {
  label: string;
  lines: readonly L[];
  /** Everything that can be done to one of them. */
  acts?: Acts<L>;
  /** The one somebody comes back from. It is brought into view. */
  chosen?: string | null;
  onOpen?: (line: L) => void;
  /** Called when the end comes near, to bring more. */
  onEnd?: (() => void) | undefined;
  /** What Space shows of one: a `QuickLook`. */
  quick?: ((line: L) => ReactNode) | undefined;
}) {
  const box = useRef<HTMLDivElement>(null);
  const end = useRef<HTMLSpanElement>(null);
  const links = () => [...(box.current?.querySelectorAll<HTMLElement>('.nb-found-main') ?? [])];
  const fieldOf = () => scrollerOf(box.current)?.querySelector<HTMLElement>('input[type=search]');
  useEffect(() => {
    const field = fieldOf();
    const listen = (e: KeyboardEvent) => {
      if (e.isComposing || (e.key !== 'ArrowDown' && e.key !== 'Enter')) return;
      const [first] = links();
      if (!first) return;
      e.preventDefault();
      first.focus();
    };
    field?.addEventListener('keydown', listen);
    return () => field?.removeEventListener('keydown', listen);
  }, []);
  useEffect(() => {
    if (chosen) box.current?.querySelector(`[data-id="${CSS.escape(chosen)}"]`)?.scrollIntoView({ block: 'center' });
  }, []);
  const looking = useQuickRows(box, lines, quick, PLACE);
  const phone = useWidth() === 'phone';
  const acts = quick ? withLook(own, looking.look, phone) : own;
  const near = useRef(onEnd);
  near.current = onEnd;
  useEffect(() => {
    if (!end.current) return;
    const look = new IntersectionObserver(([one]) => { if (one?.isIntersecting) near.current?.(); }, { root: scrollerOf(end.current), rootMargin: '600px' });
    look.observe(end.current);
    return () => look.disconnect();
  }, [lines.length]);
  return (
    <div
      ref={box} className="nb-found" role="list" aria-label={label}
      onKeyDown={(e) => {
        if (looking.onKey(e)) return e.preventDefault();
        if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
        const all = links();
        const at = all.indexOf(document.activeElement as HTMLElement);
        if (at < 0) return;
        e.preventDefault();
        const next = all[at + (e.key === 'ArrowDown' ? 1 : -1)];
        if (next) next.focus();
        else if (at === 0) fieldOf()?.focus();
      }}
    >
      {lines.map((line) => <LineOf key={line.id} line={line} acts={acts} chosen={line.id === chosen || line.id === looking.at} onOpen={onOpen} />)}
      <span ref={end} aria-hidden />
    </div>
  );
}

function LineOf<L extends FoundLine>({ line, acts, chosen, onOpen }: { line: L; acts: Acts<L>; chosen: boolean; onOpen: ((line: L) => void) | undefined }) {
  const link = useLink();
  const [menu, setMenu] = useState(false);
  const has = readyAll(acts, line).length > 0;
  const openLineMenu = (at: At) => {
    setMenu(true);
    openMenu({ at, about: line.name, acts, on: line, onClose: () => setMenu(false) });
  };
  const { ended, on } = useMenuOn(has ? openLineMenu : undefined);
  const { onClick, ...rest } = link(line.to);
  return (
    <div role="listitem" className="nb-found-line" data-id={line.id} data-menu={menu || undefined} data-chosen={chosen || undefined} {...on}>
      <a className="nb-found-main" {...rest} onClick={(e) => { if (ended()) return e.preventDefault(); onOpen?.(line); onClick(e); }}>
        <LeadMark lead={line} size={line.face ? 20 : 18} />
        <span className="nb-found-words">
          <span><b title={line.name.length > 60 ? line.name : undefined}><Marked text={line.name} marks={line.marks} /></b>{line.at !== undefined && <Ago at={line.at} />}</span>
          {line.text && <span className="nb-found-text"><Marked text={line.text} marks={line.textMarks} /></span>}
          {line.where && <small>{line.where}</small>}
        </span>
      </a>
      {has && <More about={line.name} onPress={openLineMenu} />}
    </div>
  );
}

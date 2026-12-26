// Short lists: a handful of things under each other, in a page, a panel or a
// dialog. For something with columns, or with thousands in it, use `Browse`.

import { ChevronDown } from 'lucide-react';
import { type CSSProperties, type ReactNode, useRef, useState } from 'react';
import './list.css';
import { type Acts, More, readyAll } from './acts.tsx';
import { useLink, useWho } from './host.tsx';
import { FaceAt, Ago, type Lead, LeadMark, Status } from './marks.tsx';
import { openMenu, useMenuOn } from './menu.tsx';
import { type OnPlace, useOrder } from './order.tsx';
import { useQuickRows, withLook } from './quick.tsx';
import type { At, Live, Tint, Who } from './types.ts';
import { useWidth } from './width.ts';

/** One line of a short list. */
export interface Row extends Lead {
  id: string;
  name: string;
  /** After the name, gray, such as `You`. */
  aside?: string | undefined;
  /** Under the name. */
  note?: ReactNode;
  live?: Live | undefined;
  /** At the end: a number, a time, or a control such as `Switch`. */
  end?: ReactNode;
  to?: string | undefined;
  /** It is over, or does not count: crossed out. */
  gone?: boolean | undefined;
  /** There, but not to be used. Say why in the note. */
  dim?: boolean | undefined;
  /** In a list that unfolds: there is nothing in this one. It opens instead. */
  leaf?: boolean | undefined;
}

/** A handful of things under each other, each with a name and at most one more
 * line. Rows can open, unfold, or have a menu. */
const PLACE = ['data-row', '.nb-row-main'] as const;

export function List<R extends Row>({ label, rows: given, acts: own = [], onOpen, chosen, unfold, opens = null, few = 10, onPlace, quick }: {
  /** What is in it, for someone who cannot see it. */
  label: string;
  rows: readonly R[];
  /** Everything that can be done to one of them. */
  acts?: Acts<R>;
  onOpen?: (row: R) => void;
  chosen?: string | null;
  /** What a row shows when it is pressed, right under itself. */
  unfold?: (row: R) => ReactNode;
  /** The row that is unfolded until somebody presses one, such as the step that
   * goes on right now. */
  opens?: string | null | undefined;
  /** More than this, and the rest waits behind a button. */
  few?: number;
  /** People put them in order. Each has a grip then, and all of them are shown. */
  onPlace?: OnPlace<R> | undefined;
  /** What Space shows of a row: a `QuickLook`. Nothing for a row without one. */
  quick?: ((row: R) => ReactNode) | undefined;
}) {
  const [pressed, setOpen] = useState<string | null | undefined>(undefined);
  const open = pressed === undefined ? opens : pressed;
  const [all, setAll] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const { rows, styleOf, grip, said } = useOrder(given, box, onPlace);
  const shown = all || onPlace || rows.length <= few + 2 ? rows : rows.slice(0, few);
  const looking = useQuickRows(box, shown, quick, PLACE);
  const phone = useWidth() === 'phone';
  const looks = quick ? withLook(own, looking.look, phone) : own;
  return (
    <div ref={box} className="nb-list" role="list" aria-label={label} onKeyDown={(e) => { if (looking.onKey(e)) { e.preventDefault(); e.stopPropagation(); } }}>
      {shown.map((row) => (
        <RowView
          key={row.id}
          row={row}
          acts={quick && quick(row) === undefined ? own : looks}
          chosen={chosen === row.id || looking.at === row.id}
          onPress={unfold && !row.leaf ? () => setOpen(open === row.id ? null : row.id) : onOpen && (() => onOpen(row))}
          open={unfold && !row.leaf ? open === row.id : undefined}
          grip={grip(row)}
          style={styleOf(row.id)}
        >
          {unfold && open === row.id ? unfold(row) : null}
        </RowView>
      ))}
      {shown.length < rows.length && <button type="button" className="nb-list-all" onClick={() => setAll(true)}><ChevronDown size={16} aria-hidden />Show all {rows.length.toLocaleString('en')}</button>}
      {said}
    </div>
  );
}

function RowView<R extends Row>({ row, acts, chosen, onPress, open, grip, style, children }: {
  row: R;
  acts: Acts<R>;
  chosen: boolean;
  onPress?: (() => void) | undefined;
  /** Undefined for a row that does not unfold. */
  open: boolean | undefined;
  /** What it is moved by, if it can be. */
  grip: ReactNode;
  style: CSSProperties | undefined;
  children: ReactNode;
}) {
  const link = useLink();
  const [menu, setMenu] = useState(false);
  const has = readyAll(acts, row).length > 0;
  const openRowMenu = (at: At) => {
    setMenu(true);
    openMenu({ at, about: row.name, acts, on: row, onClose: () => setMenu(false) });
  };
  const { ended, on } = useMenuOn(has ? openRowMenu : undefined);
  const inner = (
    <>
      <LeadMark lead={row} size={row.face ? 26 : 18} />
      <span className="nb-row-words">
        <span><b title={row.name.length > 30 ? row.name : undefined}>{row.name}</b>{row.aside && <i>{row.aside}</i>}</span>
        {(row.note || row.live) && <small>{row.live ? <Status live={row.live} /> : row.note}</small>}
      </span>
    </>
  );
  return (
    <div role="listitem" className="nb-row" data-row={row.id} style={style} data-held={(style?.zIndex !== undefined) || undefined} data-open={open || undefined} data-menu={menu || undefined} data-chosen={chosen || undefined} data-gone={row.gone || undefined} data-dim={row.dim || undefined} data-leaf={row.leaf || undefined} data-presses={onPress || row.to ? '' : undefined} {...on}>
      <div className="nb-row-line">
        {row.to ? <a className="nb-row-main" {...link(row.to)}>{inner}</a>
          : onPress ? <button type="button" className="nb-row-main" aria-expanded={open} aria-current={chosen || undefined} onClick={() => !ended() && onPress()}>{inner}</button>
          : <div className="nb-row-main">{inner}</div>}
        {row.end !== undefined && <span className="nb-row-end">{row.end}</span>}
        {open !== undefined && <ChevronDown className="nb-row-turn" size={15} aria-hidden />}
        {grip}
        {has && <More about={row.name} onPress={openRowMenu} />}
      </div>
      {children && <div className="nb-row-more">{children}</div>}
    </div>
  );
}

/** What is known about a thing, as names and values. For reading. To change
 * them, use `Form`. */
export function Facts({ facts }: { facts: readonly { name: string; value: ReactNode }[] }) {
  return (
    <dl className="nb-facts">
      {facts.map(({ name, value }) => <div key={name}><dt>{name}</dt><dd>{value}</dd></div>)}
    </dl>
  );
}

/** One thing someone did. */
export interface Did {
  id: string;
  /** The ID of an avatar, or a name for somebody without one. */
  who: Who;
  /** The script that did it as them, by its name. */
  through?: string | undefined;
  /** After their name: `changed the title`. */
  did: string;
  at: number;
  /** Still going on, so it has no time. */
  now?: boolean | undefined;
  /** Which thing it was, where the words do not say. */
  about?: string | undefined;
  /** Where that thing opens. */
  to?: string | undefined;
}

/** What happened lately, newest first. */
export function Feed<D extends Did>({ happened, title = 'Lately', most = 4, chosen, onPress }: {
  happened: readonly D[];
  title?: string;
  /** How many before "Show all". */
  most?: number;
  chosen?: string | null;
  /** For lines that lead somewhere, such as to an older version. */
  onPress?: (one: D) => void;
}) {
  const person = useWho();
  const link = useLink();
  const [all, setAll] = useState(false);
  if (happened.length === 0) return null;
  return (
    <section className="nb-feed" aria-label={title}>
      <h2>{title}</h2>
      {(all ? happened : happened.slice(0, most)).map((one) => {
        const inner = (
          <>
            <FaceAt who={one.who} px={20} here={one.now ?? false} />
            <span>{person(one.who).name}{one.through && <small>, through {one.through},</small>} {one.did}{one.about && <small data-about>{one.about}</small>}</span>
            {!one.now && <Ago at={one.at} />}
          </>
        );
        return onPress && !one.now
          ? <button key={one.id} type="button" data-chosen={chosen === one.id || undefined} onClick={() => onPress(one)}>{inner}</button>
          : one.to ? <a key={one.id} {...link(one.to)}>{inner}</a> : <p key={one.id}>{inner}</p>;
      })}
      {happened.length > most && !all && <button type="button" className="nb-feed-all" onClick={() => setAll(true)}>Show all {happened.length.toLocaleString('en')}</button>}
    </section>
  );
}

/** Steps, or things to tick off, such as a checklist in a task. */
export function Checklist<R extends { id: string; name: string; done: boolean }>({ label, items, onTick, tint }: {
  label: string;
  items: readonly R[];
  onTick?: (item: R, done: boolean) => void;
  tint?: Tint;
}) {
  return (
    <div className="nb-checks" role="group" aria-label={label} style={tint && { '--tint': `var(--tint-${tint})` }}>
      {items.map((one) => (
        <label key={one.id} data-done={one.done || undefined}>
          <input type="checkbox" className="nb-check" checked={one.done} disabled={!onTick} onChange={(e) => onTick?.(one, e.target.checked)} />
          <span>{one.name}</span>
        </label>
      ))}
    </div>
  );
}

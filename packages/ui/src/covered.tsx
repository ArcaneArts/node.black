// Names with values that nobody should read over a shoulder. A value shows as
// dots until somebody wants to see it, and one press copies it either way.

import { Copy as CopyIcon, Eye, EyeOff } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import './covered.css';
import { type Acts, More, readyAll } from './acts.tsx';
import { copySecret, copyText, coverUntil } from './copy.ts';
import { openMenu, useMenuOn } from './menu.tsx';
import { say } from './tell.tsx';
import type { At } from './types.ts';

/** One value with its name. */
export interface Cover {
  id: string;
  name: string;
  /** Shown as it is, such as the name somebody signs in with. */
  value?: string | undefined;
  /** Hidden, and asked for when somebody wants to see it or copy it. Null if they
   * changed their mind. Give the reason, because every time is written down. */
  get?: ((why: 'shown' | 'copied') => string | null | Promise<string | null>) | undefined;
  /** The value is over then, in milliseconds since 1970, and a new one comes after
   * `every`. For the code of an authenticator app. */
  until?: number | undefined;
  every?: number | undefined;
  /** A second line, such as why it does not count. */
  note?: string | undefined;
}

/** A value stays in sight for so long, and never while nobody looks. */
const SHOWN = 30_000;
/** Always as many, because how long a password is says something about it. */
const DOTS = '••••••••••';

/** Calls it when the page goes out of sight: another tab, another app, or a
 * phone that shows its apps beside each other. While it is `on`, an app on a
 * phone keeps the page out of the picture it takes there. */
export function useUnseen(does: () => void, on = true): void {
  const now = useRef(does);
  now.current = does;
  useEffect(() => {
    if (!on) return;
    const hidden = () => { if (document.visibilityState === 'hidden') now.current(); };
    const gone = () => now.current();
    // A phone takes its picture of the app before it says that the page is
    // hidden. On a computer another window is often where somebody looks at both.
    const isTouch = matchMedia('(pointer: coarse)').matches;
    document.addEventListener('visibilitychange', hidden);
    addEventListener('pagehide', gone);
    if (isTouch) addEventListener('blur', gone);
    const uncover = coverUntil();
    return () => {
      uncover();
      document.removeEventListener('visibilitychange', hidden);
      removeEventListener('pagehide', gone);
      removeEventListener('blur', gone);
    };
  }, [on]);
}

/** Names with their values: what somebody signs in with, or the variables of a
 * program. */
export function Covered<C extends Cover>({ label, rows, acts = [], names = false, chosen, onChoose }: {
  /** What is in it, for someone who cannot see it. */
  label: string;
  rows: readonly C[];
  /** More that can be done to one of them. Copying and showing are there. */
  acts?: Acts<C>;
  /** The names are what people look for, such as those of variables. */
  names?: boolean;
  /** Which ones are picked, for doing something with several. */
  chosen?: ReadonlySet<string>;
  onChoose?: (chosen: ReadonlySet<string>) => void;
}) {
  const choose = (id: string, to: boolean) => {
    const next = new Set(chosen);
    if (to) next.add(id); else next.delete(id);
    onChoose?.(next);
  };
  return (
    <div className="nb-secrets" role="list" aria-label={label} data-names={names || undefined}>
      {rows.map((row) => <CoverView key={row.id} row={row} acts={acts} chosen={chosen?.has(row.id) ?? false} {...(onChoose && { onChoose: (to: boolean) => choose(row.id, to) })} />)}
    </div>
  );
}

function CoverView<C extends Cover>({ row, acts, chosen, onChoose }: { row: C; acts: Acts<C>; chosen: boolean; onChoose?: (to: boolean) => void }) {
  const [shown, setShown] = useState<string | null>(null);
  const [menu, setMenu] = useState(false);
  const [busy, setBusy] = useState(false);
  const cover = useCallback(() => setShown(null), []);
  useUnseen(cover, shown !== null);
  useEffect(() => {
    if (shown === null) return;
    const timer = setTimeout(cover, SHOWN);
    return () => clearTimeout(timer);
  }, [shown, cover]);
  // Another value under the same name was never asked for.
  useEffect(cover, [row.id, row.get === undefined, cover]);

  const run = (does: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    does().catch((e: unknown) => say(e instanceof Error ? e.message : String(e))).finally(() => setBusy(false));
  };
  const copy = () => run(async () => {
    const { get, value } = row;
    if (!get) {
      say((await copyText(value ?? '')) ? `${row.name} copied` : 'This browser does not let us copy it. Select it, and copy it yourself.');
      return;
    }
    const how = shown === null ? await copySecret(() => get('copied')) : await copySecret(() => shown);
    if (how !== 'left') say(how === 'copied' ? `${row.name} copied. The clipboard forgets it in a minute.` : 'This browser does not let us copy it. Show it, and copy it yourself.');
  });
  const show = () => run(async () => setShown((await row.get?.('shown')) ?? null));

  const has = readyAll(acts, row).length > 0;
  const openRowMenu = (at: At) => {
    setMenu(true);
    openMenu({ at, about: row.name, acts, on: row, onClose: () => setMenu(false) });
  };
  const { ended, on } = useMenuOn(has ? openRowMenu : undefined);
  const value = row.get ? shown : (row.value ?? '');
  const isCode = row.until !== undefined;
  return (
    <div role="listitem" className="nb-secret" data-menu={menu || undefined} data-chosen={chosen || undefined} {...on}>
      {onChoose && <input type="checkbox" className="nb-check" checked={chosen} aria-label={`Pick ${row.name}`} onChange={(e) => onChoose(e.target.checked)} />}
      <button type="button" className="nb-secret-main" aria-label={`Copy ${row.name}`} onClick={() => !ended() && copy()}>
        <b>{row.name}</b>
        {value === null ? <span data-dots aria-label="Hidden">{DOTS}</span>
          : value === '' ? <span data-none>Empty</span>
          : <span data-mono={row.get !== undefined || undefined} data-code={isCode || undefined}>{isCode ? inHalves(value) : value}</span>}
        {row.note && <small>{row.note}</small>}
      </button>
      {isCode && <Ring until={row.until ?? 0} every={row.every ?? 30_000} />}
      {row.get && (
        <button type="button" className="nb-act" data-kind="icon" aria-label={`${shown === null ? 'Show' : 'Hide'} ${row.name}`} aria-pressed={shown !== null} onClick={shown === null ? show : cover}>
          {shown === null ? <Eye size={16} aria-hidden /> : <EyeOff size={16} aria-hidden />}
        </button>
      )}
      <button type="button" className="nb-act" data-kind="icon" tabIndex={-1} aria-hidden onClick={copy}><CopyIcon size={15} aria-hidden /></button>
      {has && <More about={row.name} onPress={openRowMenu} />}
    </div>
  );
}

/** `123456` as `123 456`, the way it is read and typed. */
const inHalves = (code: string): string => (code.length < 6 ? code : `${code.slice(0, Math.floor(code.length / 2))} ${code.slice(Math.floor(code.length / 2))}`);

/** How long a code still works. */
function Ring({ until, every }: { until: number; every: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, []);
  const left = Math.max(0, Math.min(every, until - now));
  const seconds = Math.ceil(left / 1000);
  const round = 2 * Math.PI * 12;
  return (
    <span className="nb-ring" role="timer" aria-label={`${seconds} seconds left`} data-soon={left <= 5000 || undefined}>
      <svg width={30} height={30} viewBox="0 0 30 30" aria-hidden><circle cx={15} cy={15} r={12} /><circle cx={15} cy={15} r={12} strokeDasharray={`${(left / every) * round} ${round}`} /></svg>
      <span>{seconds}</span>
    </span>
  );
}

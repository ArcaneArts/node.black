import { ArrowLeft, X } from 'lucide-react';
import { Dialog as Base } from 'radix-ui';
import { type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import './dialog.css';
import { Broken, Caught } from './broken.tsx';
import { useEntrance } from './enter.ts';
import { useUnder } from './lines.ts';
import { type Lead, LeadMark } from './marks.tsx';
import { held } from './store.ts';
import { isCalm } from './width.ts';

/** Something short that belongs to the page behind it. A dialog on a wide
 * window and a flyout on a narrow one, with the same contents. */
export function Dialog({ title, lead, wide = false, stays = false, onBack, onClose, children, foot }: {
  title: string;
  lead?: Lead;
  wide?: boolean;
  /** For a form with several fields: a click outside does not throw it away. */
  stays?: boolean;
  /** Shown as an arrow, for a step that was opened from another. */
  onBack?: (() => void) | undefined;
  onClose: () => void;
  children: ReactNode;
  /** What stays in sight under the contents: usually Cancel and one more. */
  foot?: ReactNode;
}) {
  const before = useRef<Element | null>(null);
  const now = useRef({ onClose, stays });
  now.current = { onClose, stays };
  const enters = useEntrance(true);
  const panel = useCallback((el: HTMLDivElement | null) => {
    if (!el) return;
    const all = [enters(el), pullable(el, () => now.current.onClose(), () => !now.current.stays)];
    return () => { for (const end of all) end?.(); };
  }, [enters]);
  return (
    <Base.Root open onOpenChange={(to) => !to && onClose()}>
      <Base.Portal>
        <Base.Overlay className="nb-wash" onClick={() => !stays && onClose()} />
        <Base.Content
          ref={panel}
          className="nb-dialog"
          data-wide={wide || undefined}
          aria-describedby={undefined}
          // The backdrop closes it. Radix would miss a click right after
          // opening, and would count the menu and the notices as outside.
          onInteractOutside={(e) => e.preventDefault()}
          onOpenAutoFocus={(e) => {
            before.current = document.activeElement;
            e.preventDefault();
            const box = e.currentTarget as HTMLElement;
            (firstIn(box) ?? box).focus({ preventScroll: true });
          }}
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            if (before.current instanceof HTMLElement && before.current.isConnected) before.current.focus({ preventScroll: true });
          }}
        >
          <span className="nb-grab" aria-hidden />
          <header>
            <div className="nb-feather" aria-hidden><i /><i /><i /></div>
            {onBack ? <button type="button" className="nb-act" data-kind="icon" aria-label="Back" onClick={onBack}><ArrowLeft size={18} /></button> : lead && <LeadMark lead={lead} />}
            <Base.Title title={title.length > 40 ? title : undefined}>{title}</Base.Title>
            <Base.Close className="nb-act" data-kind="icon" aria-label="Close"><X size={16} /></Base.Close>
          </header>
          <Body nested={!!onBack}>{children}</Body>
          {foot && <footer><div className="nb-feather" data-up aria-hidden><i /><i /><i /></div>{foot}</footer>}
        </Base.Content>
      </Base.Portal>
    </Base.Root>
  );
}

/** Where somebody begins to type. On a phone the keyboard would cover what was just
 * opened. */
const firstIn = (box: HTMLElement): HTMLElement | null => (matchMedia('(hover: hover)').matches ? box.querySelector<HTMLElement>('[data-first] input, [data-first] textarea, [data-first] button, input[data-first], textarea[data-first], .nb-compose textarea, .nb-compose [contenteditable=true]') : null);

function Body({ children, nested }: { children: ReactNode; nested: boolean }) {
  const scroll = useRef<HTMLDivElement>(null);
  const left = useRef(0);
  useUnder(scroll, children);
  useLayoutEffect(() => {
    const body = scroll.current;
    if (!body) return;
    body.scrollTop = nested ? 0 : left.current;
    if (nested) (firstIn(body) ?? body.parentElement?.querySelector<HTMLButtonElement>('header button'))?.focus({ preventScroll: true });
  }, [nested]);
  // A form that takes the place of what was here before: the button somebody pressed
  // is gone, and nothing has the keys.
  useEffect(() => {
    const body = scroll.current;
    if (!body) return;
    const look = new MutationObserver((all) => {
      const free = document.activeElement === document.body || document.activeElement === body.parentElement;
      if (free && all.some((one) => [...one.addedNodes].some((node) => node instanceof HTMLElement && (node.matches('[data-first]') || node.querySelector('[data-first]'))))) firstIn(body)?.focus({ preventScroll: true });
    });
    look.observe(body, { childList: true, subtree: true });
    return () => look.disconnect();
  }, []);
  return <div className="nb-dialog-body" ref={scroll} data-scroll onScroll={(e) => { if (!nested) left.current = e.currentTarget.scrollTop; }}>{children}</div>;
}

const open = held<{ id: number; of: number; draw: (close: () => void) => ReactNode; gone: (() => void) | undefined }[]>([]);
let next = 0;
/** The `Ui` that is on the page, by a number of its own. 0 while there is none. */
let here = 0;
let hosts = 0;

/** Opens a dialog from anywhere, such as from an action:
 * `show((close) => <Dialog title="Move" onClose={close}>…</Dialog>)`
 *
 * It goes when the app goes, such as when somebody is signed out. `gone` hears of
 * that, for whoever waits for an answer. */
export function show(draw: (close: () => void) => ReactNode, gone?: () => void): () => void {
  const id = next++;
  const close = () => open.set((now) => now.filter((one) => one.id !== id));
  open.set((now) => [...now, { id, of: here, draw, gone }]);
  return close;
}

/** Draws whatever was opened with `show`. `Ui` has it already. */
export function DialogHost() {
  const [of] = useState(() => ++hosts);
  // What was opened in the app knows who is signed in. The page for signing in, which
  // comes after it, does not, and must never draw it.
  useLayoutEffect(() => {
    here = of;
    open.set((now) => now.map((one) => (one.of === 0 ? { ...one, of } : one)));
    return () => {
      if (here === of) here = 0;
      const left = open.get().filter((one) => one.of === of);
      open.set((now) => now.filter((one) => one.of !== of));
      for (const one of left) one.gone?.();
    };
  }, [of]);
  return open.use().filter((one) => one.of === of).map(({ id, draw }) => {
    const close = () => open.set((now) => now.filter((one) => one.id !== id));
    return <Caught key={id} broken={(wrong, again) => <Dialog title="This did not open" onClose={close}><Broken wrong={wrong} again={again} /></Dialog>}>{draw(close)}</Caught>;
  });
}

/** Lets a finger pull the panel down from anywhere on it. What is inside
 * scrolls back to its top first. */
export function pullable(panel: HTMLElement, close: () => void, may: () => boolean): () => void {
  let from: number | null = null;
  let moved = 0;
  let inside: Element | null = null;
  const scrolled = () => {
    for (let el = inside; el && el !== panel; el = el.parentElement) if (el.scrollTop > 0) return true;
    return false;
  };
  const start = (e: TouchEvent) => {
    from = may() && innerWidth < 700 && e.touches.length === 1 ? (e.touches[0]?.clientY ?? null) : null;
    inside = e.target instanceof Element ? e.target : null;
    moved = 0;
  };
  const move = (e: TouchEvent) => {
    const y = e.touches[0]?.clientY;
    if (from === null || y === undefined) return;
    // The browser is already scrolling, or the finger went up first.
    if (!e.cancelable || (moved === 0 && (y < from - 4 || scrolled()))) {
      from = null;
      return;
    }
    if (y <= from && moved === 0) return;
    e.preventDefault();
    moved = Math.max(1, y - from);
    panel.style.translate = `0 ${moved}px`;
  };
  const end = () => {
    if (moved > 90) {
      panel.style.translate = '0 100%';
      if (!isCalm()) panel.animate([{ translate: `0 ${moved}px` }, { translate: '0 100%' }], { duration: 180, easing: 'ease-out' });
      setTimeout(close, isCalm() ? 0 : 160);
    } else if (moved > 0) {
      panel.style.translate = '';
      if (!isCalm()) panel.animate([{ translate: `0 ${moved}px` }, { translate: '0 0' }], { duration: 260, easing: 'cubic-bezier(0.16, 1, 0.3, 1)' });
    }
    from = null;
    moved = 0;
  };
  panel.addEventListener('touchstart', start, { passive: true });
  panel.addEventListener('touchmove', move, { passive: false });
  panel.addEventListener('touchend', end);
  panel.addEventListener('touchcancel', end);
  return () => {
    panel.removeEventListener('touchstart', start);
    panel.removeEventListener('touchmove', move);
    panel.removeEventListener('touchend', end);
    panel.removeEventListener('touchcancel', end);
  };
}

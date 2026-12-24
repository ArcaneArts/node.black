import { X } from 'lucide-react';
import { Dialog } from 'radix-ui';
import { type ReactNode, type RefObject, useCallback, useRef } from 'react';

/** A dialog on a wide window and a flyout on a narrow one, with the same
 * contents. Clicking outside or swiping down closes it. Focus goes in, and
 * comes back to where it was. */
export function Overlay({ title, lead, open, onClose, children, wide = false, focus }: {
  title: string;
  /** What goes before the title, such as an icon. */
  lead?: ReactNode;
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
  /** What gets focus first. Otherwise it is the panel, and Tab goes on from
   * there. */
  focus?: RefObject<HTMLElement | null>;
}) {
  const before = useRef<Element | null>(null);
  const close = useRef(onClose);
  close.current = onClose;
  const panel = useCallback((el: HTMLDivElement | null) => (el ? pullable(el, () => close.current()) : undefined), []);

  return (
    <Dialog.Root open={open} onOpenChange={(now) => !now && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="wash" />
        <Dialog.Content
          ref={panel}
          className={`overlay${wide ? ' wide' : ''}`}
          aria-describedby={undefined}
          onOpenAutoFocus={(e) => {
            before.current = document.activeElement;
            e.preventDefault();
            (focus?.current ?? (e.currentTarget as HTMLElement)).focus();
          }}
          onCloseAutoFocus={(e) => {
            e.preventDefault();
            if (before.current instanceof HTMLElement && before.current.isConnected) before.current.focus();
          }}
        >
          <span className="grab" aria-hidden />
          <header>
            {lead}
            <Dialog.Title title={title.length > 40 ? title : undefined}>{title}</Dialog.Title>
            <Dialog.Close className="icon" aria-label="Close"><X size={16} /></Dialog.Close>
          </header>
          <div className="overlay-body">{children}</div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** Lets a finger pull the panel down from anywhere on it. What is inside
 * scrolls back to its top first. */
function pullable(panel: HTMLElement, close: () => void): () => void {
  let from: number | null = null;
  let moved = 0;
  let inside: Element | null = null;
  const scrolled = () => {
    for (let el = inside; el && el !== panel; el = el.parentElement) if (el.scrollTop > 0) return true;
    return false;
  };
  const start = (e: TouchEvent) => {
    from = innerWidth < 700 && e.touches.length === 1 ? (e.touches[0]?.clientY ?? null) : null;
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
    const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (moved > 90) {
      panel.style.translate = '0 100%';
      if (!calm) panel.animate([{ translate: `0 ${moved}px` }, { translate: '0 100%' }], { duration: 180, easing: 'ease-out' });
      setTimeout(close, calm ? 0 : 160);
    } else if (moved > 0) {
      panel.style.translate = '';
      if (!calm) panel.animate([{ translate: `0 ${moved}px` }, { translate: '0 0' }], { duration: 260, easing: 'cubic-bezier(0.16, 1, 0.3, 1)' });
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

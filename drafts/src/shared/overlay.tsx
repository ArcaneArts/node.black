import { X } from 'lucide-react';
import { Dialog } from 'radix-ui';
import { type PointerEvent, type ReactNode, useRef } from 'react';

/** A dialog on a wide window and a flyout on a narrow one, with the same
 * contents. Clicking outside or swiping down closes it. */
export function Overlay({ title, lead, open, onClose, children, wide = false }: {
  title: string;
  /** What goes before the title, such as an icon. */
  lead?: ReactNode;
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const drag = useRef<{ y: number; moved: number } | null>(null);

  const start = (e: PointerEvent) => {
    const scroller = panel.current?.querySelector('.overlay-body');
    if (e.pointerType !== 'mouse' && innerWidth < 700 && (scroller?.scrollTop ?? 0) <= 0) drag.current = { y: e.clientY, moved: 0 };
  };
  const follow = (e: PointerEvent) => {
    if (!drag.current || !panel.current) return;
    drag.current.moved = Math.max(0, e.clientY - drag.current.y);
    panel.current.style.translate = `0 ${drag.current.moved}px`;
  };
  const drop = () => {
    if (drag.current && drag.current.moved > 90) onClose();
    else if (panel.current) panel.current.style.translate = '';
    drag.current = null;
  };

  return (
    <Dialog.Root open={open} onOpenChange={(now) => !now && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="wash" />
        <Dialog.Content
          ref={panel}
          className={`overlay${wide ? ' wide' : ''}`}
          aria-describedby={undefined}
          onPointerDown={start}
          onPointerMove={follow}
          onPointerUp={drop}
          onPointerCancel={drop}
        >
          <span className="grab" aria-hidden />
          <header>
            {lead}
            <Dialog.Title>{title}</Dialog.Title>
            <Dialog.Close className="icon" aria-label="Close"><X size={16} /></Dialog.Close>
          </header>
          <div className="overlay-body">{children}</div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

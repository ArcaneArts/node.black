import type { LucideIcon } from 'lucide-react';
import { DropdownMenu } from 'radix-ui';
import { type PointerEvent, useLayoutEffect, useRef, useState } from 'react';

export type Choice =
  | {
      id: string;
      label: string;
      icon: LucideIcon;
      /** The same thing, said to the command line. */
      command: string;
      does: () => void;
      keys?: string;
      checked?: boolean;
      /** Why this person cannot do it. It stays in the list, dimmed. */
      not?: string;
    }
  | '-';

export interface At {
  x: number;
  y: number;
}

/** The one menu for a thing. Right-click, touch and hold, the keyboard and the
 * visible button all open this. */
export function Menu({ at, choices, label, path, onClose }: {
  at: At | null;
  choices: Choice[];
  /** What the menu is about. Shown whole on a phone, where rows cut it off. */
  label: string;
  path?: string | undefined;
  onClose: () => void;
}) {
  const [over, setOver] = useState<string | null>(null);
  const from = useRef<Element | null>(null);
  const chosen = useRef<(() => void) | null>(null);
  const isOpen = at !== null;
  useLayoutEffect(() => {
    if (isOpen) from.current = document.activeElement;
  }, [isOpen]);
  const command = choices.find((one) => one !== '-' && one.id === over);
  return (
    <DropdownMenu.Root open={at !== null} onOpenChange={(open) => !open && onClose()}>
      <DropdownMenu.Trigger asChild>
        <span className="menu-at" style={{ left: at?.x ?? 0, top: at?.y ?? 0 }} aria-hidden tabIndex={-1} />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <>
          {at && <div className="menu-wash" />}
          <DropdownMenu.Content
            className="menu glass"
            aria-label={label}
            align="start"
            sideOffset={2}
            collisionPadding={12}
            loop
            onPointerLeave={() => setOver(null)}
            // Focus goes back first, so whatever was chosen can take it from
            // there and return it later.
            onCloseAutoFocus={(e) => {
              e.preventDefault();
              if (from.current instanceof HTMLElement) from.current.focus();
              const does = chosen.current;
              chosen.current = null;
              does?.();
            }}
          >
            <div className="menu-about">{label}</div>
            {choices.map((one, i) => {
              if (one === '-') return <DropdownMenu.Separator key={`gap${i}`} className="gap" />;
              const { id, label, icon: Icon, does, keys, checked, not } = one;
              const inner = (
                <>
                  <Icon size={16} strokeWidth={1.7} aria-hidden />
                  <span>{label}</span>
                  {(not ?? keys) && <kbd>{not ?? keys}</kbd>}
                </>
              );
              return checked === undefined ? (
                <DropdownMenu.Item key={id} disabled={not !== undefined} onSelect={() => { chosen.current = does; }} onFocus={() => setOver(id)}>{inner}</DropdownMenu.Item>
              ) : (
                <DropdownMenu.CheckboxItem key={id} checked={checked} onSelect={does} onFocus={() => setOver(id)}>
                  {inner}
                  <span className="switch" data-on={checked} aria-hidden />
                </DropdownMenu.CheckboxItem>
              );
            })}
            <div className="menu-command" aria-hidden>
              {command && command !== '-' ? command.command : path}
            </div>
          </DropdownMenu.Content>
        </>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

/** Touch and hold. Scrolling cancels it, and the tap that ends it does nothing
 * else. */
export function useHold(onHold: (at: At) => void) {
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const from = useRef<At | null>(null);
  const held = useRef(false);
  const stop = () => clearTimeout(timer.current);
  return {
    onPointerDown: (e: PointerEvent) => {
      held.current = false;
      if (e.pointerType === 'mouse') return;
      const at = { x: e.clientX, y: e.clientY };
      from.current = at;
      stop();
      timer.current = setTimeout(() => {
        held.current = true;
        navigator.vibrate?.(8);
        onHold(at);
      }, 450);
    },
    onPointerMove: (e: PointerEvent) => {
      const at = from.current;
      if (at && Math.hypot(e.clientX - at.x, e.clientY - at.y) > 8) stop();
    },
    onPointerUp: stop,
    onPointerCancel: stop,
    /** True once for the tap that ends a hold. */
    ended: () => {
      const was = held.current;
      held.current = false;
      return was;
    },
  };
}

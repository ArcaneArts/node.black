// A small menu for things inside the page, such as a table's columns. Screens
// use the menu from the component library. This one lives where React does not.

export interface Choice {
  label: string;
  run: () => void;
  off?: boolean;
  /** Leaves a little room above it. */
  apart?: boolean;
}

let shut: (() => void) | null = null;

/** Opens under this element. Gives the focus back when it closes. */
export function openMenu(anchor: HTMLElement, label: string, choices: readonly Choice[], done: () => void): void {
  shut?.();
  const menu = document.createElement('div');
  menu.className = 'ed-menu';
  menu.role = 'menu';
  menu.ariaLabel = label;
  menu.tabIndex = -1;
  const close = () => {
    shut = null;
    menu.remove();
    removeEventListener('pointerdown', outside, true);
    removeEventListener('resize', close);
    removeEventListener('scroll', close, true);
    anchor.ariaExpanded = 'false';
  };
  const outside = (event: PointerEvent) => {
    if (!(event.target instanceof Node) || !menu.contains(event.target)) close();
  };
  for (const choice of choices) {
    const item = document.createElement('button');
    item.type = 'button';
    item.role = 'menuitem';
    item.tabIndex = -1;
    item.textContent = choice.label;
    item.disabled = choice.off ?? false;
    if (choice.apart) item.classList.add('ed-apart');
    item.addEventListener('click', () => {
      close();
      choice.run();
      done();
    });
    item.addEventListener('pointermove', () => item.focus({ preventScroll: true }));
    menu.append(item);
  }
  menu.addEventListener('keydown', (event) => {
    const items = [...menu.querySelectorAll<HTMLButtonElement>('button:enabled')];
    const at = items.findIndex((item) => item === document.activeElement);
    const go = (to: number) => items[(to + items.length) % items.length]?.focus();
    if (event.key === 'ArrowDown') go(at + 1);
    else if (event.key === 'ArrowUp') go(at < 0 ? -1 : at - 1);
    else if (event.key === 'Home') go(0);
    else if (event.key === 'End') go(-1);
    else if (event.key === 'Escape' || event.key === 'Tab') {
      close();
      done();
    } else return;
    event.preventDefault();
    event.stopPropagation();
  });
  document.body.append(menu);
  const at = anchor.getBoundingClientRect();
  const { offsetWidth: width, offsetHeight: height } = menu;
  menu.style.left = `${Math.max(8, Math.min(innerWidth - width - 8, at.left))}px`;
  // Not behind a phone's keyboard.
  const seen = window.visualViewport;
  const below = seen ? seen.offsetTop + seen.height : innerHeight;
  menu.style.top = `${at.bottom + 6 + height > below ? Math.max((seen?.offsetTop ?? 0) + 8, at.top - 6 - height) : at.bottom + 6}px`;
  anchor.ariaExpanded = 'true';
  // On a phone the keyboard would go away, and everything would move.
  if (matchMedia('(pointer: fine)').matches) menu.focus({ preventScroll: true });
  addEventListener('pointerdown', outside, true);
  addEventListener('resize', close);
  addEventListener('scroll', close, true);
  shut = close;
}

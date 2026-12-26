// Browsers show the address of a link in a corner while the mouse is over it, and no
// page can turn that off. They only do it for one that has an address. So a link of
// the app gives its address away while a mouse rests on it, and has it back before
// anybody could need it.
//
// Links in what people wrote are not `ours`, and always say where they lead.

import { useEffect } from 'react';

/** What a link of the app carries, so it is told apart from one that somebody wrote. */
export const OURS = { 'data-ours': '' } as const;

interface Away { link: HTMLAnchorElement; href: string; role: string | null; tab: string | null }

/** Watches the whole page. Gives back what ends it. */
export function keepCornerClear(page: Document = document): () => void {
  let away: Away | null = null;
  /** The link under the mouse, whether it has its address or not. */
  let over: HTMLAnchorElement | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const giveBack = () => {
    clearTimeout(timer);
    if (!away) return;
    const { link, href, role, tab } = away;
    away = null;
    // React may have written a newer one meanwhile, and that one stays.
    if (!link.hasAttribute('href')) link.setAttribute('href', href);
    for (const [name, was, mine] of [['role', role, 'link'], ['tabindex', tab, '0']] as const) {
      if (link.getAttribute(name) !== mine) continue;
      if (was === null) link.removeAttribute(name);
      else link.setAttribute(name, was);
    }
  };
  const take = () => {
    const link = over;
    const href = link?.getAttribute('href') ?? null;
    if (!link || href === null) return;
    // With what is kept from before, if another address came in between.
    giveBack();
    if (!link.isConnected || link.origin !== location.origin || link.target) return;
    // Whoever is on it with the keyboard may do anything with it. A click leaves the
    // focus there too, and the mouse, so that one gives its address away again.
    const has = link === page.activeElement;
    if (has && link.matches(':focus-visible')) return;
    away = { link, href, role: link.getAttribute('role'), tab: link.getAttribute('tabindex') };
    // Before the address goes, or the focus goes with it.
    if (away.tab === null) link.setAttribute('tabindex', '0');
    if (away.role === null) link.setAttribute('role', 'link');
    link.removeAttribute('href');
    if (has && link !== page.activeElement) link.focus({ preventScroll: true });
  };
  /** Has it while something happens, and not for longer. A click comes in the same
   * go as letting the button go, and a key does what it does right away. */
  const lend = () => {
    giveBack();
    if (over) timer = setTimeout(take);
  };

  const enter = (e: PointerEvent) => {
    const link = e.pointerType === 'mouse' && e.target instanceof Element ? e.target.closest<HTMLAnchorElement>('a[data-ours]') : null;
    if (link !== over) giveBack();
    over = link;
    if (e.buttons === 0) take();
  };
  const leave = (e: PointerEvent) => { if (e.relatedTarget === null) gone(); };
  // Pressing, dragging, a new tab, and "Copy link address".
  const press = () => giveBack();
  const release = (e: PointerEvent) => { if (e.pointerType === 'mouse' && e.button !== 2) lend(); };
  const move = (e: PointerEvent) => { if (e.buttons === 0) take(); };
  const focus = (e: FocusEvent) => { if (e.target === away?.link) giveBack(); };
  const gone = () => { giveBack(); over = null; };

  const all = { capture: true, passive: true } as const;
  const on = [
    ['pointerover', enter], ['pointerout', leave], ['pointerdown', press], ['pointerup', release], ['pointermove', move],
    ['touchstart', press], ['keydown', lend], ['focusin', focus], ['contextmenu', press], ['dragstart', press],
  ] as unknown as [string, EventListener][];
  for (const [name, does] of on) page.addEventListener(name, does, all);
  const view = page.defaultView;
  view?.addEventListener('blur', giveBack);
  view?.addEventListener('pagehide', gone);
  return () => {
    for (const [name, does] of on) page.removeEventListener(name, does, all);
    view?.removeEventListener('blur', giveBack);
    view?.removeEventListener('pagehide', gone);
    gone();
  };
}

export function useClearCorner(): void {
  useEffect(() => keepCornerClear(), []);
}

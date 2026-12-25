import { Search } from 'lucide-react';
import { type ReactNode, useEffect, useRef } from 'react';
import './shell.css';
import { Alone, type OneApp } from './alone.tsx';
import { keySigns } from './acts.tsx';
import { useLink } from './host.tsx';
import { Count, type Lead, LeadMark, SyncMark } from './marks.tsx';
import type { Sync } from './types.ts';

/** Somewhere to go, in the sidebar or the bar at the bottom. */
export interface Place extends Lead {
  id: string;
  name: string;
  to: string;
  /** How many are waiting there. */
  count?: number | undefined;
  /** Someone means this person, and not only everyone. */
  loud?: boolean | undefined;
  sync?: Sync | undefined;
}

export interface PlaceGroup {
  /** Left out for the first group. */
  name?: string;
  places: readonly Place[];
}

/** The window around every screen: places on the left, or tabs at the bottom
 * where it is narrow. One per app. */
export function Shell({ groups, tabs = [], one = null, at, titlebar = 'browser', onFind, during, children }: {
  groups: readonly PlaceGroup[];
  /** The three to five that matter most, for a phone. Left out in an app for
   * one job. */
  tabs?: readonly Place[];
  /** An app for one job. On a phone its first page has what `tabs` would. */
  one?: OneApp | null;
  /** The ID of the place this screen belongs to. */
  at: string;
  /** Leaves room for the three buttons a Mac draws on top of the page. */
  titlebar?: 'browser' | 'mac';
  /** Opens the command bar. It stands above the places. For a phone, put a place
   * for searching in `tabs`. */
  onFind?: () => void;
  /** What goes on while somebody looks around, such as a call. Under the places,
   * or above the tabs. It stays the same one on every page. */
  during?: ReactNode;
  children: ReactNode;
}) {
  const link = useLink();
  const shell = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const box = shell.current;
    const seen = window.visualViewport;
    if (!box || !seen || !matchMedia('(pointer: coarse)').matches) return;
    // Focus survives keyboard dismissal. Measure the space actually lost, as
    // in the editor's keys bar, ignoring pinch zoom and browser chrome.
    const full = new Map<number, number>();
    const measure = () => {
      const width = Math.round(seen.width * seen.scale);
      const height = seen.height * seen.scale;
      const tallest = Math.max(full.get(width) ?? 0, height);
      full.set(width, tallest);
      const open = tallest - height > 120 && !!box.querySelector('input:focus, textarea:focus, [contenteditable=true]:focus');
      box.toggleAttribute('data-keyboard', open);
      if (open) box.style.setProperty('--keyboard-top', `${Math.round(seen.offsetTop + seen.height)}px`);
    };
    measure();
    seen.addEventListener('resize', measure);
    seen.addEventListener('scroll', measure);
    box.addEventListener('focusin', measure);
    box.addEventListener('focusout', measure);
    return () => {
      seen.removeEventListener('resize', measure);
      seen.removeEventListener('scroll', measure);
      box.removeEventListener('focusin', measure);
      box.removeEventListener('focusout', measure);
    };
  }, []);
  return (
    <Alone value={one}>
    <div ref={shell} className="nb-shell" data-titlebar={titlebar} data-alone={one ? '' : undefined}>
      <div className="nb-left">
        <nav className="nb-side" aria-label="Places">
          {titlebar === 'mac' && <span className="nb-titlebar" aria-hidden />}
          {onFind && (
            <button type="button" className="nb-place nb-place-find" aria-haspopup="dialog" aria-current={at === 'search' ? 'page' : undefined} onClick={onFind}>
              <Search className="nb-lead" size={17} strokeWidth={1.6} aria-hidden />
              <span>Search</span>
              <kbd>{keySigns('Mod+K')}</kbd>
            </button>
          )}
          {groups.filter((one) => one.places.length > 0).map((group, i) => (
            <div key={group.name ?? i} className="nb-side-group">
              {group.name && <h2>{group.name}</h2>}
              {group.places.map((one) => (
                <a key={one.id} className="nb-place" {...link(one.to)} aria-current={at === one.id ? 'page' : undefined} data-news={(one.loud && one.count !== 0) || undefined}>
                  <LeadMark lead={one} size={one.face ? 14 : 17} />
                  <span>{one.name}</span>
                  {one.count !== undefined && <Count of={one.count} loud={one.loud ?? false} />}
                  {one.sync && <SyncMark sync={one.sync} />}
                </a>
              ))}
            </div>
          ))}
        </nav>
        <div className="nb-during">{during}</div>
      </div>
      <main className="nb-main">{children}</main>
      {tabs.length > 0 && <nav className="nb-tabbar" aria-label="Places" style={{ '--tabs': tabs.length }}>
        <div className="nb-feather" data-up aria-hidden><i /><i /><i /></div>
        {tabs.map((one) => (
          <a key={one.id} {...link(one.to)} aria-current={at === one.id ? 'page' : undefined}>
            <span className="nb-tabbar-icon">
              <LeadMark lead={one} size={one.face ? 20 : 22} />
              {(one.count ?? 0) > 0 && <i data-loud={one.loud || undefined}><span className="nb-hidden">{one.count} waiting</span></i>}
            </span>
            <span>{one.name}</span>
          </a>
        ))}
      </nav>}
    </div>
    </Alone>
  );
}

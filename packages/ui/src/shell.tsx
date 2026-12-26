import { Search } from 'lucide-react';
import { type ReactNode, useEffect, useRef } from 'react';
import './shell.css';
import { Alone, type OneApp } from './alone.tsx';
import { type Acts, keySigns } from './acts.tsx';
import { useLink } from './host.tsx';
import { useBar, useUnder } from './lines.ts';
import { Count, type Lead, LeadMark } from './marks.tsx';
import { type Inside, SideGroup } from './side.tsx';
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
  /** It opens up below itself, such as an app with several calendars. */
  inside?: Inside | undefined;
}

export interface PlaceGroup {
  /** Left out for the first group. */
  name?: string;
  places: readonly Place[];
  /** What can be done to one of them: a right-click, a finger that holds it, or
   * the three dots. */
  acts?: Acts<Place>;
  /** People put these in order themselves, by dragging one or with Alt and an
   * arrow. Put the same in `acts` for a finger. */
  onMove?: (id: string, to: number) => void;
  /** Not all of them are shown, or `less` can be. */
  more?: { less: boolean; does: () => void } | undefined;
  /** What an app for one job has in it, such as its calendars: the first five and
   * then "Show more", as below an app that is open. The IDs are those of nodes. */
  few?: true;
}

/** What is about whoever is signed in, and not about a place. */
export interface You {
  person?: Place | undefined;
  /** Below the name, for something they should know wherever they are, such as
   * `Offline`. One or two words. */
  note?: string | undefined;
  /** What waits for them. */
  bell?: Place | undefined;
}

/** The window around every screen: places on the left, or tabs at the bottom
 * where it is narrow. One per app. */
export function Shell({ top, groups, you, tabs = [], one = null, at, titlebar = 'browser', onFind, during, children }: {
  /** Where everything begins. It stays at the top while the places scroll. */
  top?: Place | undefined;
  groups: readonly PlaceGroup[];
  /** Stays at the bottom while the places scroll. A phone has it in `tabs`. */
  you?: You | undefined;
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
  /** What goes on while somebody looks around, such as a call. Above `you`, or
   * above the tabs. It stays the same one on every page. */
  during?: ReactNode;
  children: ReactNode;
}) {
  const link = useLink();
  const shell = useRef<HTMLDivElement>(null);
  const [over, list, below] = [useRef<HTMLDivElement>(null), useRef<HTMLDivElement>(null), useRef<HTMLDivElement>(null)];
  useBar(over, list, { tells: '--over' });
  useBar(below, list, { tells: '--below' });
  useUnder(list);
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
          <div className="nb-side-top" ref={over}>
            <div className="nb-feather" aria-hidden><i /><i /><i /></div>
            {titlebar === 'mac' && <span className="nb-titlebar" aria-hidden />}
            {onFind && (
              <button type="button" className="nb-place nb-place-find" aria-haspopup="dialog" aria-current={at === 'search' ? 'page' : undefined} onClick={onFind}>
                <Search className="nb-lead" size={17} strokeWidth={1.6} aria-hidden />
                <span>Search</span>
                <kbd>{keySigns('Mod+K')}</kbd>
              </button>
            )}
            {top && <SideGroup group={{ places: [top] }} at={at} />}
          </div>
          <div className="nb-side-list" ref={list} data-scroll>
            {groups.filter((one) => one.places.length > 0).map((group, i) => <SideGroup key={group.name ?? i} group={group} at={at} />)}
          </div>
        </nav>
        <div className="nb-side-foot" ref={below}>
          <div className="nb-feather" data-up aria-hidden><i /><i /><i /></div>
          <div className="nb-during">{during}</div>
          {you && <YouHere you={you} at={at} />}
        </div>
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

/** Who is signed in, and what waits for them. */
function YouHere({ you: { person, note, bell }, at }: { you: You; at: string }) {
  const link = useLink();
  const current = (one: Place) => (at === one.id ? 'page' : undefined);
  return (
    <nav className="nb-you" aria-label="You">
      {person && (
        <a className="nb-place" {...link(person.to)} aria-current={current(person)} title={person.name.length > 9 ? person.name : undefined}>
          <LeadMark lead={person} size={24} />
          <span>{person.name}{note && <small>{note}</small>}</span>
        </a>
      )}
      {bell && (
        <a className="nb-place nb-you-bell" {...link(bell.to)} aria-current={current(bell)} aria-label={bell.count ? `${bell.name}, ${bell.count} new` : bell.name} title={bell.name}>
          <LeadMark lead={bell} size={18} />
          {bell.count !== undefined && <Count of={bell.count} loud={bell.loud ?? false} />}
        </a>
      )}
    </nav>
  );
}

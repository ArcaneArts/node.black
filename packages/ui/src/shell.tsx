import { Search } from 'lucide-react';
import type { ReactNode } from 'react';
import './shell.css';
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
export function Shell({ groups, tabs, at, titlebar = 'browser', onFind, during, children }: {
  groups: readonly PlaceGroup[];
  /** The three to five that matter most, for a phone. */
  tabs: readonly Place[];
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
  return (
    <div className="nb-shell" data-titlebar={titlebar}>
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
      <nav className="nb-tabbar" aria-label="Places" style={{ '--tabs': tabs.length }}>
        {tabs.map((one) => (
          <a key={one.id} {...link(one.to)} aria-current={at === one.id ? 'page' : undefined}>
            <span className="nb-tabbar-icon">
              <LeadMark lead={one} size={one.face ? 20 : 22} />
              {(one.count ?? 0) > 0 && <i data-loud={one.loud || undefined}><span className="nb-hidden">{one.count} waiting</span></i>}
            </span>
            <span>{one.name}</span>
          </a>
        ))}
      </nav>
    </div>
  );
}

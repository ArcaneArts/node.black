import { ArrowLeft, PanelRight } from 'lucide-react';
import { type ReactNode, type RefObject, useEffect, useLayoutEffect, useRef, useState } from 'react';
import './screen.css';
import { type Acts, ActMenu, useOffer } from './acts.tsx';
import { Corner, useAlone } from './alone.tsx';
import { Dialog } from './dialog.tsx';
import { Edge, useWide } from './edge.tsx';
import { useBack } from './host.tsx';
import { useBar, useUnder } from './lines.ts';
import { openMenu, useMenuOn } from './menu.tsx';
import { Count, Faces, type Lead, LeadMark } from './marks.tsx';
import { PathBar, type PathPart, type Suggest } from './path.tsx';
import { type Aside, useAside, usePull } from './pull.tsx';
import type { Icon } from './types.ts';
import { Taken, useWidth } from './width.ts';

/** What stands beside the contents: a look at what is chosen, or comments. */
export interface Panel {
  /** Such as `Preview` or `Comments`. */
  name: string;
  icon?: Icon;
  /** Shown beside the icon, such as how many comments there are. */
  count?: number;
  children: ReactNode;
  /** `button` puts it behind a button where there is no room, and it opens as
   * a flyout. `foot` does the same, and on a phone the button stands next to
   * `History`, which leaves more room for the name. `menu` has no button, because
   * an action opens it with `open`. `gone` leaves it out, for a look at what opens
   * anyway. */
  narrow?: 'button' | 'foot' | 'menu' | 'gone';
  /** Closed until someone asks for it. */
  closed?: boolean;
  /** To open and close it from outside. */
  open?: boolean;
  onOpen?: (open: boolean) => void;
}

/** What the tab of the browser is called where no screen says it. */
const PLAIN = typeof document === 'undefined' ? '' : document.title;
/** Names the tab after what is on the screen, so ten of them can be told apart,
 * and so can the steps behind the Back button. */
function useTitle(name: string | null): void {
  useEffect(() => {
    if (!name) return;
    document.title = PLAIN && PLAIN !== name ? `${name} · ${PLAIN}` : name;
    return () => { document.title = PLAIN; };
  }, [name]);
}

/** How much of a long name has to be in sight. A phone has room for little else. */
const ENOUGH = 180;
/** Where the name would be cut off or something would hang over the edge, the
 * bar gives way in steps: first the faces, because "Share" in the menu opens the
 * same list, and then the words on the main button. */
function useRoomForName(bar: RefObject<HTMLElement | null>, phone: boolean, again: string): void {
  useLayoutEffect(() => {
    const at = bar.current;
    if (!at) return;
    const isTight = () => {
      const [name, does] = [at.querySelector('h1'), at.querySelector('.nb-bar-does')];
      if (!name || !does) return false;
      const [is, next, all] = [name, does, at].map((one) => one.getBoundingClientRect()) as [DOMRect, DOMRect, DOMRect];
      const cut = name.scrollWidth > name.clientWidth + 1 && (phone || name.clientWidth < ENOUGH);
      return cut || is.right > next.left - 8 || next.right > all.right + 1;
    };
    const fit = () => {
      at.removeAttribute('data-tight');
      for (const step of ['faces', 'faces words']) {
        if (!isTight()) return;
        at.setAttribute('data-tight', step);
      }
    };
    fit();
    const size = new ResizeObserver(fit);
    size.observe(at);
    // A button that comes later takes room from the name, and not from the bar.
    const name = at.querySelector('h1');
    if (name) size.observe(name);
    return () => {
      size.disconnect();
      at.removeAttribute('data-tight');
    };
  }, [bar, phone, again]);
}

/** One screen: a bar that says where you are, the contents, and what belongs
 * beside or under them. Everything scrolls under the bar. */
export function Screen<T = void>(props: {
  /** Where this is in the tree. Each part can be pressed, and one can be typed. */
  path?: readonly PathPart[];
  suggest?: Suggest;
  /** For a screen that is not in the tree, such as an app. */
  title?: string;
  lead?: Lead;
  /** Where the arrow goes. Always shown on a phone, and next to a `title`. */
  back?: { to: string; name: string } | undefined;
  /** Everyone who has access, as faces. Pressing them opens sharing. */
  who?: { ids: readonly string[]; here?: readonly string[]; onPress: () => void } | undefined;
  /** Everything that can be done here: the three dots, right-click on the
   * page, keys and the command bar. */
  acts?: Acts<T>;
  on?: T;
  /** Up to three icons that are used all the time: `<Act quiet …/>` */
  tools?: ReactNode;
  /** The one thing this screen is for: `<Act main …/>` or `<ActMenu main …/>` */
  main?: ReactNode;
  /** `Strip` or `Offline`, above the contents. */
  strip?: ReactNode;
  panel?: Panel | undefined;
  /** Stays at the bottom while the rest scrolls, such as `Compose`. */
  foot?: ReactNode;
  /** `reading` keeps lines short. `full` has no edges, for `Split` and
   * `Canvas`. */
  room?: 'normal' | 'reading' | 'full';
  /** What pulling the first page of an app for one job does. Left out, it looks
   * again for everything on it. */
  pull?: (() => Promise<unknown> | void) | undefined;
  /** For a finger that goes sideways over the page of an app for one job, such as to
   * the next day. Rows with a `swipe` keep theirs, so use one or the other. */
  aside?: Aside | undefined;
  children: ReactNode;
}) {
  const { path, suggest, title, lead, back: given, who, acts = [], on, tools, main, strip, panel, foot, room = 'normal', pull, aside, children } = props;
  const width = useWidth();
  const link = useBack(given === undefined);
  const alone = useAlone(given !== undefined);
  const first = alone?.first === true;
  // Without tabs, a page that every app has needs a way back too.
  const back = given ?? (alone && !first ? alone.home : undefined);
  const whole = useRef<HTMLDivElement>(null);
  const wide = useWide('panel');
  const scroller = useRef<HTMLDivElement>(null);
  const [beside, setBeside] = useState(!panel?.closed);
  const [flyout, setFlyout] = useState(false);
  const name = title ?? path?.at(-1)?.name ?? '';
  const roomy = width === 'desktop';
  const narrow = panel?.narrow ?? 'button';
  const isOpen = panel?.open ?? (roomy ? beside : flyout);
  const setOpen = (to: boolean) => {
    if (roomy) setBeside(to);
    else setFlyout(to);
    panel?.onOpen?.(to);
  };
  useOffer(acts, on as T, name);
  useTitle(name);
  const bar = useRef<HTMLElement>(null);
  useBar(bar, scroller, { still: room === 'full' });
  useRoomForName(bar, width === 'phone', `${name} ${who?.ids.length} ${panel?.count}`);
  useUnder(scroller, room);
  const pulled = usePull(scroller, bar, first && room !== 'full' ? (pull ?? alone.again) : undefined);
  useAside(scroller, bar, first ? aside : undefined);
  const { on: menu } = useMenuOn(acts.length > 0 ? (at) => openMenu({ at, about: name, acts, on: on as T }) : undefined);
  const showsPanel = panel && isOpen && roomy;
  const PanelIcon = panel?.icon ?? PanelRight;
  const inFoot = narrow === 'foot' && width === 'phone' && foot !== undefined && foot !== null && foot !== false;
  const button = panel && (roomy || (narrow !== 'gone' && narrow !== 'menu')) && (
    <button
      type="button"
      className="nb-act nb-panel-button"
      data-kind={inFoot ? 'button' : 'icon'}
      data-counted={panel.count ? '' : undefined}
      aria-label={panel.count ? `${panel.name}, ${panel.count}` : panel.name}
      title={panel.name}
      aria-pressed={isOpen}
      onClick={() => setOpen(!isOpen)}
    >
      <PanelIcon size={18} aria-hidden />
      {panel.count !== undefined && <Count of={panel.count} />}
    </button>
  );

  return (
    <div ref={whole} className="nb-screen" data-room={room} data-beside={showsPanel || undefined} style={wide}>
      <div className="nb-screen-main" {...menu}>
        {pulled}
        <header className="nb-bar" ref={bar}>
          <div className="nb-feather" aria-hidden><i /><i /><i /></div>
          {back && (
            <a className="nb-act nb-back" data-kind="icon" data-always={title !== undefined || undefined} {...link(back.to)} aria-label={alone && !alone.own ? 'Back' : `Back to ${back.name}`}><ArrowLeft size={18} /></a>
          )}
          {lead && <LeadMark lead={lead} />}
          {path && title === undefined ? <PathBar path={path} {...(suggest && { suggest })} /> : <h1 className="nb-title" title={name.length > 40 ? name : undefined}>{name}</h1>}
          <div className="nb-bar-does">
            {who && <button type="button" className="nb-who" aria-label="Who has access" onClick={who.onPress}><Faces who={who.ids} here={who.here ?? []} /></button>}
            {acts.length > 0 && <ActMenu acts={acts} on={on as T} about={name} />}
            {tools}
            {!inFoot && button}
            {first ? <Corner of={alone} /> : main}
          </div>
        </header>
        <div className="nb-scroll" data-scroll data-head="64" data-foot={foot ? 120 : width === 'phone' && (!alone || first) ? 74 : 0} ref={scroller}>
          {strip}
          {children}
        </div>
        {first && main && <div className="nb-float">{main}</div>}
        {foot && (
          <div className="nb-foot" data-button={inFoot || undefined}>
            <div className="nb-feather" data-up aria-hidden><i /><i /><i /></div>
            {foot}
            {inFoot && button}
          </div>
        )}
      </div>
      {showsPanel && <Edge side="panel" name={panel.name} box={whole} />}
      {showsPanel && <aside className="nb-panel" aria-label={panel.name} data-scroll>{panel.children}</aside>}
      {panel && !roomy && narrow !== 'gone' && isOpen && <Dialog title={panel.name} onClose={() => setOpen(false)}><div className="nb-panel-in">{panel.children}</div></Dialog>}
    </div>
  );
}

/** For the contents of a `Panel`: `foot` stays at the bottom while the rest
 * scrolls, such as the bar for writing under a thread. */
export function WithFoot({ foot, children }: { foot: ReactNode; children: ReactNode }) {
  return (
    <div className="nb-footed">
      <div className="nb-panel-in" data-scroll>{children}</div>
      <div className="nb-footed-foot">{foot}</div>
    </div>
  );
}

/** How wide the list of a `Split` with a `title` is, unless somebody has room to spare
 * and made it wider. The stylesheet has it too. */
const LIST = 264;

/** A list with whatever is chosen from it next to it. On a phone it is one or
 * the other, and the screen's back arrow returns to the list. For mail, chat
 * and notes. It goes inside a `Screen` with `room="full"`. With a `title` it is
 * the other way round: the list has a bar of its own, and what is chosen is a
 * whole `Screen`, with its own bar, `panel` and `foot`. */
export function Split({ list, label, title, tools, main, pull, none, children }: {
  list: ReactNode;
  /** What the list is, such as `Messages`. */
  label: string;
  /** What stands above the list. */
  title?: string;
  /** One or two icons next to the title: `<Act quiet …/>` */
  tools?: ReactNode;
  /** What people come to the list to do, such as write a note. It stands after the
   * `tools`, and at the bottom right on a phone in an app for one job. */
  main?: ReactNode;
  /** What pulling the list does there. Left out, it looks again. */
  pull?: (() => Promise<unknown> | void) | undefined;
  /** What stands beside the list while nothing is chosen: `<Nothing …>` with the
   * first thing to do. Left out where the list is empty too, and on a phone. */
  none?: ReactNode;
  /** What is chosen, or null for only the list. */
  children: ReactNode;
}) {
  const open = children !== null && children !== undefined && children !== false;
  const whole = useRef<HTMLDivElement>(null);
  const wide = useWide('list');
  const top = useRef<HTMLElement>(null);
  const bar = useRef<HTMLElement>(null);
  // What is chosen is a screen, and names the tab itself.
  useTitle(open ? null : (title ?? null));
  useBar(bar, top);
  useUnder(top, label);
  const alone = useAlone(open);
  const first = alone?.first === true;
  const pulled = usePull(top, bar, first ? (pull ?? alone.again) : undefined);
  if (title === undefined) {
    return (
      <div className="nb-split" data-open={open || undefined}>
        <div className="nb-split-in">{pulled}<section ref={top} className="nb-split-list" aria-label={label} data-scroll>{list}</section></div>
        <section className="nb-split-page" data-scroll>{open ? children : none}</section>
      </div>
    );
  }
  // One name for the page: the list, or what was chosen from it.
  const Title = open ? 'h2' : 'h1';
  return (
    <div ref={whole} className="nb-split" data-whole data-open={open || undefined} style={wide}>
      <div className="nb-split-side">
        {pulled}
        <header className="nb-bar" ref={bar}>
          <div className="nb-feather" aria-hidden><i /><i /><i /></div>
          <Title className="nb-title">{title}</Title>
          {(tools || main || first) && <div className="nb-bar-does">{tools}{first ? <Corner of={alone} /> : main}</div>}
        </header>
        <section ref={top} className="nb-split-list nb-scroll" aria-label={label} data-scroll data-head="64">
          {list}
        </section>
        {first && main && <div className="nb-float">{main}</div>}
      </div>
      <Edge side="list" name={title} box={whole} />
      <div className="nb-split-page" data-none={!open || undefined}><Taken value={LIST}>{open ? children : none}</Taken></div>
    </div>
  );
}

/** A part of a page with a short name. */
export function Section({ title, act, quiet = false, children }: {
  title?: string;
  /** At the other end of the title: `<Act plain …/>` */
  act?: ReactNode;
  /** A small gray name, for parts that are looked at and seldom changed. */
  quiet?: boolean;
  children: ReactNode;
}) {
  return (
    <section className="nb-section" data-quiet={quiet || undefined}>
      {(title || act) && <header>{title && <h2>{title}</h2>}{act}</header>}
      {children}
    </section>
  );
}

/** Two or three parts beside each other, and under each other where it is
 * narrow. */
export function Beside({ children }: { children: ReactNode }) {
  return <div className="nb-beside">{children}</div>;
}

export interface Tab<Id extends string = string> {
  id: Id;
  name: string;
  count?: number;
}

/** Different sides of one thing, such as a pull request's talk and its
 * changes. Not for going somewhere else. */
export function Tabs<Id extends string>({ label, tabs, at, onGo }: { label: string; tabs: readonly Tab<Id>[]; at: Id; onGo: (to: Id) => void }) {
  return (
    <div
      className="nb-tabs"
      role="tablist"
      aria-label={label}
      onKeyDown={(e) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
        if (!step) return;
        const i = tabs.findIndex((one) => one.id === at);
        const to = tabs[(i + step + tabs.length) % tabs.length];
        if (to) onGo(to.id);
        e.currentTarget.querySelectorAll<HTMLElement>('[role=tab]')[(i + step + tabs.length) % tabs.length]?.focus();
        e.preventDefault();
      }}
    >
      {tabs.map((one) => (
        <button key={one.id} type="button" role="tab" aria-selected={one.id === at} tabIndex={one.id === at ? 0 : -1} onClick={() => onGo(one.id)}>
          {one.name}{one.count !== undefined && one.count > 0 && <small>{one.count.toLocaleString('en')}</small>}
        </button>
      ))}
    </div>
  );
}

// Telling someone something: what just happened, that there is nothing here,
// that it is still coming, or that it is not for them.

import { CircleAlert, Diamond, KeyRound, type LucideIcon, X } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import './tell.css';
import { Act, type Action, ActRow, isTyping, type Once, pressed } from './acts.tsx';
import { useHost, useWords } from './host.tsx';
import { Faces, SyncMark } from './marks.tsx';
import { held } from './store.ts';
import { listed } from './words.ts';

interface Notice {
  id: number;
  text: string;
  undo?: (() => void) | undefined;
}
const notices = held<Notice[]>([]);
let next = 0;

/** Says what just happened, with a way back if there is one. Use this instead
 * of asking first. Returns what takes the notice away. */
export function say(text: string, undo?: () => void): () => void {
  const id = next++;
  const close = () => notices.set((now) => now.filter((one) => one.id !== id));
  notices.set((now) => [...now.slice(-3), { id, text, undo }]);
  setTimeout(close, undo ? 9000 : 4500);
  return close;
}

const close = (id: number) => notices.set((all) => all.filter((one) => one.id !== id));

/** Draws the notices. `Ui` has it already. Command+Z takes back what the newest
 * one offers, so nobody has to reach it in time. A text keeps its own undo. */
export function NoticeHost() {
  const now = notices.use();
  useEffect(() => {
    const listen = (e: KeyboardEvent) => {
      const last = notices.get().findLast((one) => one.undo);
      if (!last || e.defaultPrevented || isTyping(e.target) || !pressed(e, 'Mod+Z')) return;
      e.preventDefault();
      close(last.id);
      last.undo?.();
    };
    addEventListener('keydown', listen);
    return () => {
      removeEventListener('keydown', listen);
      // The app went, such as when somebody was signed out. Taking something back was
      // theirs, and says what they did to whoever comes next.
      notices.set((all) => all.filter((one) => !one.undo));
    };
  }, []);
  return (
    <div className="nb-notices" role="status">
      {now.map(({ id, text, undo }) => (
        <div key={id} className="nb-notice nb-glass">
          <span>{text}</span>
          {undo && <button type="button" className="nb-act" data-kind="plain" onClick={() => { undo(); close(id); }}>Undo</button>}
          <button type="button" className="nb-act" data-kind="icon" aria-label="Dismiss" onClick={() => close(id)}><X size={14} /></button>
        </div>
      ))}
    </div>
  );
}

/** Takes the place of the contents: a short sentence, why, and the one thing
 * to do about it. */
export function Nothing({ title, children, act, others = [], icon: Shape }: {
  title: string;
  /** What to do, or why it is empty. One or two sentences. */
  children?: ReactNode;
  act?: Once | undefined;
  /** Other ways, for whoever cannot do that. Two or three at most. */
  others?: readonly Once[];
  icon?: LucideIcon;
}) {
  return (
    <div className="nb-nothing">
      {Shape && <Shape size={44} strokeWidth={1.4} aria-hidden />}
      <p className="nb-nothing-title">{title}</p>
      {children && <p>{children}</p>}
      {others.length > 0 ? <ActRow>{act && <Act do={act} main />}{others.map((one, i) => <Act key={i} do={one} />)}</ActRow> : act && <Act do={act} main />}
    </div>
  );
}

/** For something this person may not open. Names who decides. */
export function NoAccess({ name, admins, onAsk }: { name: string; admins: readonly string[]; onAsk: () => void }) {
  const { person } = useHost();
  const [asked, setAsked] = useState(false);
  const who = listed(admins.map((id) => person(id).name), { or: true, most: 3 }) || 'An Admin';
  return (
    <Nothing
      title={`You cannot open ${name}`}
      act={{ label: asked ? 'Asked' : 'Ask for access', icon: KeyRound, not: () => (asked ? 'They have been asked' : undefined), does: () => { setAsked(true); onAsk(); } }}
    >
      {who} decides who can. Asking sends one notice, however often you press it.
    </Nothing>
  );
}

/** Offline, for something that was never brought to this device. */
export function NotHere({ name }: { name: string }) {
  const { device } = useHost();
  return (
    <Nothing title={`${name} is not on ${device}`}>
      It opens when you are back online. To have it with you next time, choose <b className="nb-with-mark"><SyncMark sync="always" />Always sync</b> while you are connected.
    </Nothing>
  );
}

/** One line at the top of a page that something there needs, or that explains
 * what is on it. */
export function Strip({ title, children, tone = 'attention', act, who = [] }: {
  title?: string;
  children?: ReactNode;
  tone?: 'attention' | 'trouble' | 'quiet';
  act?: Action<void> | Once | undefined;
  /** Whom it is about. Their faces take the place of the mark. */
  who?: readonly string[];
}) {
  const Shape = tone === 'trouble' ? CircleAlert : Diamond;
  return (
    <div className="nb-strip" data-tone={tone} data-who={who.length > 0 || undefined} role="status">
      {who.length > 0 ? <Faces who={who} /> : <Shape size={tone === 'trouble' ? 14 : 12} aria-hidden />}
      <p>{title && <b>{title} </b>}{children}</p>
      {act && <Act do={act} plain />}
    </div>
  );
}

/** Says how old the page is while there is no connection. */
export function Offline({ since, children }: {
  /** When it was last up to date. 0 if nobody knows, or not yet. */
  since: number;
  /** What happens to changes made now. */
  children?: ReactNode;
}) {
  const { clock, heading } = useWords();
  const day = heading(since);
  return <Strip title="No connection.">{since > 0 && <>This is how it looked {day === 'Today' ? '' : `${day.toLowerCase()} `}at {clock(since)}. </>}{children}</Strip>;
}

const LINES = [44, 66, 31, 52, 74, 38, 60, 47];

/** The shape of what is on its way, so nothing jumps when it arrives. */
export function Loading({ as = 'rows' }: { as?: 'rows' | 'page' | 'pictures' | 'side' }) {
  if (as === 'pictures') return <div className="nb-loading" data-as="pictures" role="status" aria-label="Loading">{LINES.map((_, i) => <i key={i} />)}</div>;
  if (as === 'page') {
    return (
      <div className="nb-loading" data-as="page" role="status" aria-label="Loading">
        <i data-big />
        {[94, 88, 61, 0, 97, 82, 90, 40, 0, 85, 92, 58].map((wide, i) => <i key={i} style={{ width: `${wide}%` }} />)}
      </div>
    );
  }
  if (as === 'side') return <div className="nb-loading" data-as="side" role="status" aria-label="Loading"><i data-face /><i /><i /><i /></div>;
  return (
    <div className="nb-loading" data-as="rows" role="status" aria-label="Loading">
      {LINES.map((wide, i) => <p key={i}><i /><span style={{ width: `${wide / 2}%` }} /></p>)}
    </div>
  );
}

/** A page with nothing around it: signing in, an invitation, or something to
 * decide. `wide` if there is more on it than a few fields. */
export function Front({ title, note, wide = false, children }: { title: string; note?: ReactNode; wide?: boolean; children?: ReactNode }) {
  return (
    <main className="nb-front" data-wide={wide || undefined} data-scroll>
      <div>
        <h1>{title}</h1>
        {note && <p>{note}</p>}
        {children}
      </div>
    </main>
  );
}

// What people say to each other: comments on a thing, a chat, a mail thread.

import { Check, ChevronDown, CornerDownRight } from 'lucide-react';
import { type ReactNode, type Ref, useEffect, useLayoutEffect, useRef, useState } from 'react';
import './talk.css';
import { type Action, type Acts, Act, ActMenu, readyAll } from './acts.tsx';
import { Compose, type ComposeHandle } from './compose.tsx';
import { useHost, useWords } from './host.tsx';
import { scrollerOf } from './lines.ts';
import { Ago, FaceAt, Faces, Status } from './marks.tsx';
import { openMenu, useMenuOn } from './menu.tsx';
import { count } from './words.ts';

export interface Remark {
  id: string;
  who: string;
  at: number;
  text: string;
  /** Written without a connection. */
  waiting?: boolean | undefined;
}

/** A comment with its answers. */
export interface Talk {
  id: string;
  remarks: readonly [Remark, ...Remark[]];
  /** The words it is about. */
  quote?: string | undefined;
  /** Such as `On the version from 12 Dec`. */
  note?: string | undefined;
}

/** Comments on a thing, and the bar to add one. Goes in the `panel` of a
 * `Screen`. */
export function Comments({ talks, chosen = null, onChoose, onWrite, onReply, onDone, about, onNotAbout, tools, not, ref }: {
  talks: readonly Talk[];
  chosen?: string | null;
  onChoose?: (id: string | null) => void;
  onWrite: (text: string) => void;
  onReply: (id: string, text: string) => void;
  onDone: (id: string) => void;
  /** What a new comment points at. */
  about?: ReactNode;
  onNotAbout?: () => void;
  tools?: ReactNode;
  /** For someone who can only read: why, and `<Act plain …/>` to ask. */
  not?: ReactNode;
  ref?: Ref<ComposeHandle>;
}) {
  return (
    <section className="nb-comments" aria-label="Comments">
      {talks.length > 0 && (
        <div className="nb-talks">
          {talks.map((one) => <TalkView key={one.id} talk={one} on={chosen === one.id} can={not === undefined} onChoose={onChoose} onReply={onReply} onDone={onDone} />)}
        </div>
      )}
      <Compose
        {...(ref && { ref })}
        label={talks.length === 0 ? 'Write the first comment' : 'Write a comment'}
        onSend={(text) => onWrite(text)}
        about={about}
        {...(onNotAbout && { onNotAbout })}
        tools={tools}
        not={not}
      />
    </section>
  );
}

function TalkView({ talk, on, can, onChoose, onReply, onDone }: {
  talk: Talk;
  on: boolean;
  can: boolean;
  onChoose: ((id: string | null) => void) | undefined;
  onReply: (id: string, text: string) => void;
  onDone: (id: string) => void;
}) {
  const { person } = useHost();
  const box = useRef<HTMLElement>(null);
  useEffect(() => {
    if (on) box.current?.scrollIntoView({ block: 'nearest' });
  }, [on]);
  const [first] = talk.remarks;
  return (
    <article ref={box} className="nb-talk" data-on={on || undefined}>
      {onChoose && <button type="button" className="nb-cover" aria-pressed={on} aria-label={`${person(first.who).name}: ${first.text}`} onClick={() => onChoose(on ? null : talk.id)} />}
      {talk.remarks.map((one) => (
        <div key={one.id} className="nb-remark">
          <FaceAt who={one.who} px={24} />
          <p className="nb-remark-head"><b>{person(one.who).name}</b><Ago at={one.at} /></p>
          {one === first && talk.quote && <q>{talk.quote}</q>}
          <p>{one.text}</p>
          {one.waiting && <Status live={{ tone: 'attention', text: 'Waiting to send' }} />}
          {one === first && talk.note && <small>{talk.note}</small>}
        </div>
      ))}
      {can && <span className="nb-talk-done"><Act do={{ label: 'Done with this comment', icon: Check, does: () => onDone(talk.id) }} quiet /></span>}
      {on && can && <Compose label="Reply" onSend={(text) => onReply(talk.id, text)} />}
    </article>
  );
}

/** One message in a chat or a mail thread. */
export interface Message {
  id: string;
  who: string;
  at: number;
  /** Text, or what the editor or a `Canvas` draws. */
  body: ReactNode;
  /** For a letter: who it went to. */
  to?: string | undefined;
  /** For a letter that is closed: its first words. */
  start?: string | undefined;
  edited?: boolean | undefined;
  /** Still going out, or it could not. */
  state?: 'sending' | 'waiting' | 'failed' | undefined;
  /** Marks under it: `{ sign: '👍', who: ['sam'] }`. */
  reactions?: readonly { sign: string; who: readonly string[] }[] | undefined;
  /** Answers in their own thread. */
  replies?: { count: number; who: readonly string[]; last: number } | undefined;
  /** What it answers. */
  answers?: { who: string; text: string } | undefined;
  /** It means whoever is looking. */
  loud?: boolean | undefined;
}

const TOGETHER = 5 * 60_000;

/** Messages in the order they were written. `talk` is a chat, close together
 * and by day. `letters` is mail, one block each, with the old ones closed. */
export function Thread<M extends Message>({ label, messages, as = 'talk', acts = [], quick = [], onReact, onReplies, onOlder, newFrom, typing = [] }: {
  label: string;
  messages: readonly M[];
  as?: 'talk' | 'letters';
  acts?: Acts<M>;
  /** The two or three shown when a message is pointed at. */
  quick?: readonly Action<M>[];
  onReact?: (message: M, sign: string) => void;
  /** Opens the answers to a message. */
  onReplies?: (message: M) => void;
  /** Called near the top, to bring what came before. */
  onOlder?: () => void;
  /** The ID of the first one that is new to this person. */
  newFrom?: string | undefined;
  /** Who is writing right now. */
  typing?: readonly string[];
}) {
  const { person } = useHost();
  const { heading, midnight } = useWords();
  const box = useRef<HTMLDivElement>(null);
  const kept = useRef<{ first: string | undefined; height: number; end: boolean }>({ first: undefined, height: 0, end: true });
  const letters = as === 'letters';
  const last = messages.at(-1)?.id;
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());

  // Stays at the end while someone reads the end, and stays put when older
  // ones arrive above.
  useLayoutEffect(() => {
    const outer = scrollerOf(box.current);
    if (!outer || letters) return;
    const was = kept.current;
    const older = was.first !== undefined && was.first !== messages[0]?.id;
    if (older && !was.end) outer.scrollTop += outer.scrollHeight - was.height;
    else if (was.end || was.first === undefined) outer.scrollTop = outer.scrollHeight;
    kept.current = { first: messages[0]?.id, height: outer.scrollHeight, end: was.end };
  }, [messages, letters]);
  useEffect(() => {
    const outer = scrollerOf(box.current);
    if (!outer || letters) return;
    const look = () => {
      kept.current.end = outer.scrollHeight - outer.scrollTop - outer.clientHeight < 60;
      kept.current.height = outer.scrollHeight;
      if (outer.scrollTop < 400) onOlder?.();
    };
    outer.addEventListener('scroll', look, { passive: true });
    const size = new ResizeObserver(() => { if (kept.current.end) outer.scrollTop = outer.scrollHeight; });
    size.observe(outer);
    if (box.current) size.observe(box.current);
    return () => {
      outer.removeEventListener('scroll', look);
      size.disconnect();
    };
  }, [onOlder, letters]);

  return (
    <div ref={box} className="nb-thread" data-as={as} role="log" aria-label={label}>
      {messages.map((one, i) => {
        const before = messages[i - 1];
        const day = !letters && (!before || midnight(before.at) !== midnight(one.at));
        const isNew = one.id === newFrom;
        const joined = !letters && !day && !isNew && before?.who === one.who && one.at - before.at < TOGETHER && !one.answers;
        return [
          day && <h2 key={`day-${one.id}`} className="nb-thread-day">{heading(one.at)}</h2>,
          isNew && <p key="new" className="nb-thread-new">New</p>,
          letters
            ? <Letter key={one.id} message={one} acts={acts} quick={quick} open={one.id === last || open.has(one.id) || newFrom === one.id} onOpen={() => setOpen((now) => { const next = new Set(now); if (!next.delete(one.id)) next.add(one.id); return next; })} fixed={one.id === last} />
            : <Said key={one.id} message={one} joined={joined} acts={acts} quick={quick} onReact={onReact} onReplies={onReplies} />,
        ];
      })}
      {typing.length > 0 && <p className="nb-thread-typing" role="status"><Faces who={typing} size="small" /><span>{typing.length > 2 ? 'Several people are' : `${typing.map((id) => person(id).name).join(' and ')} ${typing.length > 1 ? 'are' : 'is'}`} writing</span></p>}
    </div>
  );
}

const STATE = {
  sending: { tone: 'quiet', text: 'Sending' },
  waiting: { tone: 'attention', text: 'Goes out when you are back online' },
  failed: { tone: 'trouble', text: 'Not sent' },
} as const;

function Said<M extends Message>({ message, joined, acts, quick, onReact, onReplies }: {
  message: M;
  joined: boolean;
  acts: Acts<M>;
  quick: readonly Action<M>[];
  onReact: ((message: M, sign: string) => void) | undefined;
  onReplies: ((message: M) => void) | undefined;
}) {
  const { person, me } = useHost();
  const { clock, weekday, ago } = useWords();
  const { name, is } = person(message.who);
  const [menu, setMenu] = useState(false);
  const has = readyAll(acts, message).length > 0;
  const { on } = useMenuOn(has ? (at) => {
    // Selected words get the browser's own menu.
    setMenu(true);
    openMenu({ at, about: `${name}, ${clock(message.at)}`, acts, on: message, onClose: () => setMenu(false) });
  } : undefined);
  return (
    <article className="nb-said" data-joined={joined || undefined} data-menu={menu || undefined} data-loud={message.loud || undefined} data-state={message.state} aria-label={`${name}, ${clock(message.at)}`} {...on}>
      {message.answers && <p className="nb-said-answers"><CornerDownRight size={13} aria-hidden /><b>{person(message.answers.who).name}</b><span>{message.answers.text}</span></p>}
      {joined ? <time className="nb-said-time" title={weekday(message.at)}>{clock(message.at)}</time> : <FaceAt who={message.who} px={32} />}
      <div className="nb-said-in">
        {!joined && <p className="nb-said-head"><b>{name}</b>{is === 'avatar' && <i>AI</i>}<time title={weekday(message.at)}>{clock(message.at)}</time></p>}
        <div className="nb-said-body">{message.body}{message.edited && <small> (edited)</small>}</div>
        {message.state && <Status live={STATE[message.state]} />}
        {message.reactions && message.reactions.length > 0 && (
          <div className="nb-reactions">
            {message.reactions.map((one) => (
              <button key={one.sign} type="button" aria-pressed={one.who.includes(me)} title={one.who.map((id) => person(id).name).join(', ')} onClick={() => onReact?.(message, one.sign)}><span>{one.sign}</span>{one.who.length}</button>
            ))}
          </div>
        )}
        {message.replies && message.replies.count > 0 && (
          <button type="button" className="nb-replies" onClick={() => onReplies?.(message)}><Faces who={message.replies.who} size="small" /><b>{count(message.replies.count, 'reply', 'replies')}</b><span>{ago(message.replies.last)}</span></button>
        )}
      </div>
      {(has || quick.length > 0 || onReact) && (
        <div className="nb-said-does nb-glass">
          {onReact && ['👍', '✅'].map((sign) => <button key={sign} type="button" className="nb-act" data-kind="icon" aria-label={`React with ${sign}`} onClick={() => onReact(message, sign)}>{sign}</button>)}
          {quick.map((one) => <Act key={one.id} do={one as Action<unknown>} on={message as unknown} quiet />)}
          {has && <ActMenu acts={acts} on={message} about={`${name}, ${clock(message.at)}`} />}
        </div>
      )}
    </article>
  );
}

function Letter<M extends Message>({ message, acts, quick, open, onOpen, fixed }: { message: M; acts: Acts<M>; quick: readonly Action<M>[]; open: boolean; onOpen: () => void; fixed: boolean }) {
  const { person } = useHost();
  const { moment } = useWords();
  const { name } = person(message.who);
  return (
    <article className="nb-letter" data-open={open || undefined}>
      <header>
        <button type="button" className="nb-letter-main" aria-expanded={open} disabled={fixed} onClick={onOpen}>
          <FaceAt who={message.who} px={32} />
          <span><b>{name}</b><small>{open ? (message.to ? `To ${message.to}` : '') : message.start}</small></span>
          <Ago at={message.at} />
          {!fixed && <ChevronDown size={15} aria-hidden />}
        </button>
        {open && quick.map((one) => <Act key={one.id} do={one as Action<unknown>} on={message as unknown} quiet />)}
        {open && <ActMenu acts={acts} on={message} about={`${name}, ${moment(message.at)}`} />}
      </header>
      {open && <div className="nb-letter-body">{message.body}{message.state && <Status live={STATE[message.state]} />}</div>}
    </article>
  );
}


// What people say to each other: comments on a thing, a chat, a mail thread.

import { ArrowDown, Check, ChevronDown, CornerDownRight, Download, Pin, SmilePlus } from 'lucide-react';
import { type ReactNode, type Ref, useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react';
import './talk.css';
import { type Action, type Acts, Act, ActMenu, readyAll, under } from './acts.tsx';
import { Compose, type ComposeHandle } from './compose.tsx';
import { keyOf, useHost, useLink, useWho, useWords } from './host.tsx';
import { Ago, FaceAt, Faces, Status } from './marks.tsx';
import { openMenu, useMenuOn } from './menu.tsx';
import { Picture } from './picture.tsx';
import { QuickLook, QuickPage, useQuickRows } from './quick.tsx';
import { pickSign } from './sign.tsx';
import { SaidText } from './text.tsx';
import type { Live, Who } from './types.ts';
import { Before, useHeld } from './hold.ts';
import { count } from './words.ts';

export interface Remark {
  id: string;
  who: string;
  /** The script that wrote it as them, by its name. */
  through?: string | undefined;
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
  /** The address of what it is about, if that is only one thing in here. */
  to?: string | undefined;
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
  const link = useLink();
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
          <p className="nb-remark-head"><b>{person(one.who).name}</b>{one.through && <i title={`${one.through} wrote this as ${person(one.who).name}`}>{one.through}</i>}<Ago at={one.at} /></p>
          {one === first && talk.quote && <q>{talk.quote}</q>}
          <div><SaidText text={one.text} /></div>
          {one.waiting && <Status live={{ tone: 'attention', text: 'Waiting to send' }} />}
          {one === first && talk.note && <small>{talk.note}</small>}
          {one === first && talk.to && <small><a {...link(talk.to)}>See what it is about</a></small>}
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
  /** The ID of a user, or `{ name, address }` for somebody without an account.
   * Never put a name where an ID goes: a stranger could be called `sam`. */
  who: Who;
  /** An AI wrote it on that person's account: what the AI is called. It stands
   * where nobody can miss it. */
  through?: string | undefined;
  /** A few words after the name, such as where it was written. */
  aside?: string | undefined;
  at: number;
  /** Text, or what the editor or a `Canvas` draws. */
  body: ReactNode;
  /** What hangs on it: `Shots`, or a `List` of the things it is about. */
  under?: ReactNode;
  /** The ID of whoever pinned it. */
  pinned?: string | undefined;
  /** For a letter: who it went to. */
  to?: string | undefined;
  /** For a letter that is closed: its first words. */
  start?: string | undefined;
  edited?: boolean | undefined;
  /** Still going out, or it could not. Or in your own words, such as when it
   * will go. */
  state?: 'sending' | 'waiting' | 'failed' | Live | undefined;
  /** Marks under it: `{ sign: '👍', who: ['sam'] }`. `others` are people without
   * an account, of whom not every name may be known. */
  reactions?: readonly { sign: string; who: readonly string[]; others?: { count: number; names: readonly string[] } | undefined }[] | undefined;
  /** Answers in their own thread. */
  replies?: { count: number; who: readonly Who[]; last: number } | undefined;
  /** What it answers. */
  answers?: { who: Who; text: string } | undefined;
  /** It means whoever is looking. */
  loud?: boolean | undefined;
  /** Something that happened and nobody said: `pushed 2 commits`. A quiet line
   * with the name, the body and the time, and nothing else. */
  note?: boolean | undefined;
}

export interface ThreadHandle {
  /** Shows a message in the middle and marks it for a moment. If it is not in
   * `messages` yet, it goes there as soon as it is. */
  goTo: (id: string) => void;
  /** Shows the newest. While there is more below, it asks for the end first. */
  goToEnd: () => void;
}

const TOGETHER = 5 * 60_000;

/** Messages in the order they were written. `talk` is a chat, close together
 * and by day. `letters` is mail, one block each, with the old ones closed. */
export function Thread<M extends Message>({ label, messages, as = 'talk', acts = [], quick = [], signs = ['👍', '✅'], onReact, onReplies, onOlder, onNewer, onEnd, onRead, newFrom, at, below = 0, typing = [], ref }: {
  label: string;
  /** Keep a few hundred, and drop some at the far end while someone reads on.
   * What is in sight stays where it is. */
  messages: readonly M[];
  as?: 'talk' | 'letters';
  acts?: Acts<M>;
  /** The two or three shown when a message is pointed at. */
  quick?: readonly Action<M>[];
  /** The marks that take one press. Any other is behind the button next to
   * them. */
  signs?: readonly string[];
  onReact?: ((message: M, sign: string) => void) | undefined;
  /** Opens the answers to a message. */
  onReplies?: ((message: M) => void) | undefined;
  /** Brings what came before. Leave it out once the first message is here. */
  onOlder?: (() => void) | undefined;
  /** Brings what comes after. Give it only while there is more below: without
   * it the last message is the newest, and the thread stays at the end. */
  onNewer?: (() => void) | undefined;
  /** Brings the newest ones, for the button that goes there. Only needed with
   * `onNewer`. */
  onEnd?: (() => void) | undefined;
  /** How far somebody has read: the last message that was in sight while they
   * were looking at this window. Only ever goes forward. */
  onRead?: ((id: string) => void) | undefined;
  /** The ID of the first one that is new to this person. It opens there. */
  newFrom?: string | undefined;
  /** Opens at this message instead, such as one from a search. */
  at?: string | undefined;
  /** How many new ones are below what is in sight, for the button. */
  below?: number;
  /** Who is writing right now. */
  typing?: readonly string[];
  ref?: Ref<ThreadHandle>;
}) {
  const { person } = useHost();
  const { heading, midnight } = useWords();
  const letters = as === 'letters';
  const last = messages.at(-1)?.id;
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const { box, note, away, marked, goTo, goToEnd } = useHeld({ ids: useMemo(() => messages.map((one) => one.id), [messages]), on: !letters, start: at ?? undefined, newFrom, onOlder, onNewer, onEnd, onRead });
  useImperativeHandle(ref, () => ({ goTo, goToEnd }), [goTo, goToEnd]);

  return (
    <div ref={box} className="nb-thread" data-as={as} role="log" aria-label={label}>
      <Before note={note} />
      {messages.map((one, i) => {
        const before = messages[i - 1];
        const day = !letters && (!before || midnight(before.at) !== midnight(one.at));
        const isNew = one.id === newFrom;
        const joined = !letters && !day && !isNew && !before?.note && before !== undefined && keyOf(before.who) === keyOf(one.who) && before.through === one.through && one.at - before.at < TOGETHER && !one.answers;
        return [
          day && <h2 key={`day-${one.id}`} className="nb-thread-day">{heading(one.at)}</h2>,
          isNew && <p key="new" className="nb-thread-new">New</p>,
          letters
            ? <Letter key={one.id} message={one} acts={acts} quick={quick} open={one.id === last || open.has(one.id) || newFrom === one.id} onOpen={() => setOpen((now) => { const next = new Set(now); if (!next.delete(one.id)) next.add(one.id); return next; })} fixed={one.id === last} />
            : one.note
              ? <Noted key={one.id} message={one} marked={marked === one.id} />
              : <Said key={one.id} message={one} joined={joined} marked={marked === one.id} acts={acts} quick={quick} signs={signs} onReact={onReact} onReplies={onReplies} />,
        ];
      })}
      {typing.length > 0 && !onNewer && <p className="nb-thread-typing" role="status"><Faces who={typing} size="small" /><span>{typing.length > 2 ? 'Several people are' : `${typing.map((id) => person(id).name).join(' and ')} ${typing.length > 1 ? 'are' : 'is'}`} writing</span></p>}
      {away && !letters && (
        <div className="nb-thread-down">
          <button type="button" className="nb-act nb-glass" data-kind="button" aria-label={below > 0 ? `${count(below, 'new message')} below` : 'Go to the newest'} onClick={goToEnd}><ArrowDown size={16} aria-hidden />{below > 0 && <span>{below > 99 ? '99+' : below} new</span>}</button>
        </div>
      )}
    </div>
  );
}

/** Something that happened, between the messages. */
function Noted({ message, marked }: { message: Message; marked: boolean }) {
  const person = useWho();
  const { clock, weekday } = useWords();
  return <p className="nb-noted" data-message={message.id} data-marked={marked || undefined}><b>{person(message.who).name}</b> <span>{message.body}</span> <time title={weekday(message.at)}>{clock(message.at)}</time></p>;
}

const STATE = {
  sending: { tone: 'quiet', text: 'Sending' },
  waiting: { tone: 'attention', text: 'Goes out when you are back online' },
  failed: { tone: 'trouble', text: 'Not sent' },
} as const;

function Said<M extends Message>({ message, joined, marked, acts: given, quick, signs, onReact, onReplies }: {
  message: M;
  joined: boolean;
  marked: boolean;
  acts: Acts<M>;
  quick: readonly Action<M>[];
  signs: readonly string[];
  onReact: ((message: M, sign: string) => void) | undefined;
  onReplies: ((message: M) => void) | undefined;
}) {
  const { me } = useHost();
  const person = useWho();
  const { clock, weekday, ago } = useWords();
  const { name, address } = person(message.who);
  const [menu, setMenu] = useState(false);
  const spot = useRef({ x: 0, y: 0 });
  // A finger has no bar to point at, so reacting is in the menu as well.
  const acts: Acts<M> = onReact ? [{ id: 'message.react', label: 'React', icon: SmilePlus, does: () => pickSign(spot.current, (sign) => onReact(message, sign)) }, ...given] : given;
  const has = readyAll(acts, message).length > 0;
  const { on } = useMenuOn(has ? (at) => {
    spot.current = at;
    // Selected words get the browser's own menu.
    setMenu(true);
    openMenu({ at, about: `${name}, ${clock(message.at)}`, acts, on: message, onClose: () => setMenu(false) });
  } : undefined);
  return (
    <article className="nb-said" data-message={message.id} data-marked={marked || undefined} data-joined={joined || undefined} data-menu={menu || undefined} data-loud={message.loud || undefined} data-state={typeof message.state === 'object' ? 'later' : message.state} aria-label={`${name}${message.through ? ` through ${message.through}` : ''}, ${clock(message.at)}`} {...on}>
      {message.pinned !== undefined && <p className="nb-said-answers"><Pin size={13} aria-hidden /><span>Pinned by {person(message.pinned).name}</span></p>}
      {message.answers && <p className="nb-said-answers"><CornerDownRight size={13} aria-hidden /><b>{person(message.answers.who).name}</b><span>{message.answers.text}</span></p>}
      {joined ? <time className="nb-said-time" title={weekday(message.at)}>{clock(message.at)}</time> : <FaceAt who={message.who} px={32} />}
      <div className="nb-said-in">
        {!joined && <p className="nb-said-head"><b>{name}</b>{message.through && <i title={`${message.through} wrote this as ${name}`}>{message.through}</i>}{(message.aside ?? (address !== name && address)) && <small>{message.aside ?? address}</small>}<time title={weekday(message.at)}>{clock(message.at)}</time></p>}
        {message.body !== '' && <div className="nb-said-body">{typeof message.body === 'string' ? <SaidText text={message.body} /> : message.body}{message.edited && <small> (edited)</small>}</div>}
        {message.under && <div className="nb-said-under">{message.under}</div>}
        {message.state && <Status live={typeof message.state === 'object' ? message.state : STATE[message.state]} />}
        {message.reactions && message.reactions.length > 0 && (
          <div className="nb-reactions">
            {message.reactions.map((one) => (
              <button key={one.sign} type="button" aria-pressed={one.who.includes(me)} title={[...(one.others?.names ?? []), ...one.who.map((id) => person(id).name)].join(', ')} onClick={() => onReact?.(message, one.sign)}><span>{one.sign}</span>{one.who.length + (one.others?.count ?? 0)}</button>
            ))}
            {onReact && <button type="button" aria-label="React with something else" onClick={(e) => pickSign(under(e.currentTarget), (sign) => onReact(message, sign))}><SmilePlus size={14} /></button>}
          </div>
        )}
        {message.replies && message.replies.count > 0 && (
          <button type="button" className="nb-replies" onClick={() => onReplies?.(message)}><Faces who={message.replies.who} size="small" /><b>{count(message.replies.count, 'reply', 'replies')}</b><span>{ago(message.replies.last)}</span></button>
        )}
      </div>
      {(has || quick.length > 0 || onReact) && (
        <div className="nb-said-does nb-glass">
          {onReact && signs.map((sign) => <button key={sign} type="button" className="nb-act" data-kind="icon" aria-label={`React with ${sign}`} onClick={() => onReact(message, sign)}>{sign}</button>)}
          {onReact && <button type="button" className="nb-act" data-kind="icon" aria-label="React with something else" onClick={(e) => pickSign(under(e.currentTarget), (sign) => onReact(message, sign))}><SmilePlus size={16} /></button>}
          {quick.map((one) => <Act key={one.id} do={one as Action<unknown>} on={message as unknown} quiet />)}
          {given.length > 0 && <ActMenu acts={given} on={message} about={`${name}, ${clock(message.at)}`} />}
        </div>
      )}
    </article>
  );
}

export interface Shot {
  id: string;
  /** What it shows, for someone who cannot see it. */
  name: string;
  /** Its address. */
  source: string;
  /** How large it is, if that is known, for its shape. */
  width?: number | undefined;
  height?: number | undefined;
  /** Where a press leads. Without it, the picture opens large, right here. */
  to?: string | undefined;
  /** Keeps it on this device. */
  onSave?: (() => void) | undefined;
}

/** Pictures that came with a message, side by side. Their place is kept free
 * while they load, so nothing around them moves. */
export function Shots({ label, all, quick = largeShot }: {
  label: string;
  all: readonly Shot[];
  /** What Space shows of one, and a press where it leads nowhere: a `QuickLook`. Left
   * out, the picture. */
  quick?: (one: Shot) => ReactNode;
}) {
  const link = useLink();
  const box = useRef<HTMLDivElement>(null);
  const looking = useQuickRows(box, all, quick, PLACE);
  const [broken, setBroken] = useState<ReadonlySet<string>>(new Set());
  return (
    <div ref={box} className="nb-shots" role="group" aria-label={label} onKeyDown={(e) => { if (looking.onKey(e)) { e.preventDefault(); e.stopPropagation(); } }}>
      {all.map((one) => {
        const inner = broken.has(one.id) ? <span>{one.name}</span> : <img src={one.source} alt={one.name} loading="lazy" draggable={false} onError={() => setBroken((now) => new Set(now).add(one.id))} />;
        const shape = { aspectRatio: String(Math.min(2.4, Math.max(0.6, (one.width ?? 4) / (one.height ?? 3)))) };
        return one.to ? <a key={one.id} data-shot={one.id} className="nb-shot" style={shape} title={one.name} {...link(one.to)}>{inner}</a>
          : <button key={one.id} type="button" data-shot={one.id} className="nb-shot" style={shape} title={one.name} onClick={() => looking.look(one)}>{inner}</button>;
      })}
    </div>
  );
}

const PLACE = ['data-shot', '.nb-shot'] as const;
/** One picture in a quick look, for a list of `Shots` with other things in it too. */
export const largeShot = (one: Shot) => (
  <QuickLook name={one.name} note="Picture" lead={{ picture: one.source }} on={one} does={one.onSave && <Act do={{ label: 'Download', icon: Download, does: one.onSave }} />}>
    <QuickPage key={one.id} room="full"><Picture src={one.source} name={one.name} /></QuickPage>
  </QuickLook>
);

function Letter<M extends Message>({ message, acts, quick, open, onOpen, fixed }: { message: M; acts: Acts<M>; quick: readonly Action<M>[]; open: boolean; onOpen: () => void; fixed: boolean }) {
  const { moment } = useWords();
  const { name, address } = useWho()(message.who);
  return (
    <article className="nb-letter" data-open={open || undefined}>
      <header>
        <button type="button" className="nb-letter-main" aria-expanded={open} disabled={fixed} onClick={onOpen}>
          <FaceAt who={message.who} px={32} />
          <span><b>{name}{address && address !== name && <i>{address}</i>}</b><small>{open ? (message.to ? `To ${message.to}` : '') : message.start}</small></span>
          <Ago at={message.at} />
          {!fixed && <ChevronDown size={15} aria-hidden />}
        </button>
        {open && quick.map((one) => <Act key={one.id} do={one as Action<unknown>} on={message as unknown} quiet />)}
        {open && <ActMenu acts={acts} on={message} about={`${name}, ${moment(message.at)}`} />}
      </header>
      {open && <div className="nb-letter-body">{typeof message.body === 'string' ? <SaidText text={message.body} /> : message.body}{message.state && <Status live={typeof message.state === 'object' ? message.state : STATE[message.state]} />}</div>}
    </article>
  );
}


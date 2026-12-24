import {
  ArrowDown, ArrowLeft, ArrowUp, ChevronLeft, ChevronRight, Diamond, Ellipsis, ExternalLink, KeyRound, MessageSquare, Pencil,
} from 'lucide-react';
import { type ReactNode, type RefObject, useEffect, useRef, useState } from 'react';
import { flushSync } from 'react-dom';
import { eyes, user } from '../../data/people.ts';
import { clock, count, day, NOW } from '../../data/time.ts';
import type { Item } from '../../data/types.ts';
import { ask, choicesFor, type Doing } from '../../shared/choices.ts';
import { device, Face, Faces, KIND, KindIcon, Where } from '../../shared/marks.tsx';
import { useMedia } from '../../shared/media.ts';
import { type At, type Choice, Menu, useHold } from '../../shared/menu.tsx';
import { Move } from '../../shared/move.tsx';
import { Overlay } from '../../shared/overlay.tsx';
import { PathBar } from '../../shared/path-bar.tsx';
import { go, href, nowGrown, replace, usePlace } from '../../shared/router.ts';
import { above, edit, find, get, pathOf, sharesOn, useStore } from '../../shared/store.ts';
import { say } from '../../shared/toast.tsx';
import { Naming } from '../tree/list.tsx';
import { returnTo } from '../tree/tree.tsx';
import {
  activityOf, bringBack, comment, finish, forkOf, pick, picturesBeside, type Place, reply, split, type Thread, threadsOf, versionsOf,
} from './data.ts';
import { History } from './history.tsx';
import { Pick } from './pick.tsx';
import { Picture } from './picture.tsx';
import { Side, type SideProps } from './side.tsx';
import { Page } from './words.tsx';

const list = new Intl.ListFormat('en', { type: 'disjunction' });

/** Which button moved on to this picture, so it can keep the keyboard. */
let stepped: 'Next picture' | 'Previous picture' | 'keys' | null = null;

export function File({ item }: { item: Item }) {
  useStore();
  const { shows } = usePlace();
  const me = eyes(shows);
  const pretend = shows.get('case');
  const offline = pretend === 'offline';
  const loading = pretend === 'loading';
  const phone = useMedia('(max-width: 699px)');
  const roomy = useMedia('(min-width: 1080px)');

  const shares = sharesOn(item.id);
  // Nobody shares their own folder with themselves.
  const owner = above(item.id).findLast((one) => one.kind === 'person' || one.kind === 'avatar')?.id.replace(/^u-/, '');
  const level = owner === me ? 'admin' : shares.find((one) => one.who === me)?.level;
  const people = [...new Set([...(owner ? [owner] : []), ...shares.map((one) => one.who)])];
  const closed = item.closed || pretend === 'no-access' || level === undefined;
  const missing = offline && item.sync === 'online';
  const admins = list.format(people.filter((id) => id !== me && (id === owner || shares.some((one) => one.who === id && one.level === 'admin'))).map((id) => user(id).name));
  const can = level !== 'read';
  const not = can ? undefined : 'Needs Write';

  const versions = versionsOf(item);
  const last = versions.length - 1;
  const asked = Number(shows.get('v') ?? Number.NaN);
  const [back, setBack] = useState<number | null>(asked >= 1 && asked <= last ? asked - 1 : null);
  const at = back ?? last;
  const past = at < last;
  const shown = versions[at];
  const fork = forkOf(item);

  const threads = threadsOf(item);
  const [chosen, setChosen] = useState<string | null>(shows.get('comment'));
  const [place, setPlace] = useState<Place | null>(pretend === 'write' ? { quote: 'Payments' } : null);
  const [placing, setPlacing] = useState(pretend === 'point');
  const [side, setSide] = useState(true);
  const [sheet, setSheet] = useState(!roomy && (shows.has('comment') || pretend === 'write'));
  const [menu, setMenu] = useState<At | null>(null);
  const [naming, setNaming] = useState(false);
  const [moving, setMoving] = useState(false);
  const scroller = useRef<HTMLDivElement>(null);
  const composer = useRef<HTMLTextAreaElement>(null);
  const { ended: _, ...hold } = useHold(setMenu);

  // Pictures can be gone through without leaving.
  const beside = item.kind === 'picture' && !closed && !missing ? picturesBeside(item) : [];
  const spot = beside.indexOf(item.id);
  // A person is an account and also a folder, and a file goes back to the folder.
  const parent = get(item.parent ?? 'root');
  const folder = href(pathOf(parent.id), parent.kind === 'person' || parent.kind === 'avatar' ? 'files' : '');
  const nearby = (by: number) => find(beside[spot + by] ?? '');
  const quiet = new URLSearchParams([...shows].filter(([name, value]) => name === 'as' || value === 'offline')).toString();
  const step = (by: 1 | -1, how: typeof stepped) => {
    const next = nearby(by);
    if (!next) return;
    stepped = how;
    returnTo(item.parent ?? 'root', next.id);
    nowGrown(next.id);
    replace(href(pathOf(next.id), quiet));
  };
  // Opening something is what brings it to this device.
  useEffect(() => {
    if (item.sync === 'online' && !closed && !offline && !loading) edit(item.id, { sync: 'here' });
  }, []);

  // The bars blur only while something is under them.
  useEffect(() => {
    const outer = scroller.current;
    const main = outer?.parentElement;
    if (!outer || !main) return;
    const look = () => {
      const end = outer.querySelector('.file-page')?.lastElementChild?.getBoundingClientRect().bottom ?? 0;
      main.toggleAttribute('data-over', outer.scrollTop > 1);
      main.toggleAttribute('data-under', end > (main.querySelector('.file-dock')?.getBoundingClientRect().top ?? innerHeight));
    };
    look();
    outer.addEventListener('scroll', look, { passive: true });
    const size = new ResizeObserver(look);
    size.observe(outer);
    for (const one of outer.children) size.observe(one);
    return () => {
      outer.removeEventListener('scroll', look);
      size.disconnect();
    };
  }, [at, fork]);

  // Looking back at a long page, the change itself should be in sight.
  useEffect(() => {
    const outer = scroller.current;
    const change = past ? outer?.querySelector('ins, del, .gone') : null;
    if (!outer || !change) return;
    const top = change.getBoundingClientRect().top - outer.getBoundingClientRect().top;
    if (top < 80 || top > outer.clientHeight - 200) outer.scrollTop += top - outer.clientHeight * 0.36;
  }, [at, past]);

  const latest = useRef({ step, rename: () => {} });
  latest.current = { step, rename: () => can && !closed && setNaming(true) };
  useEffect(() => {
    if (stepped && stepped !== 'keys') document.querySelector<HTMLElement>(`[aria-label="${stepped}"]`)?.focus();
    const listen = (e: globalThis.KeyboardEvent) => {
      if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight' && e.key !== 'F2') return;
      // Zoomed in, the arrow keys move around the picture instead.
      if (e.defaultPrevented || e.metaKey || e.altKey || (e.target instanceof HTMLElement && e.target.closest('input, textarea, [role=menu], [role=dialog]'))) return;
      e.preventDefault();
      if (e.key === 'F2') latest.current.rename();
      else latest.current.step(e.key === 'ArrowRight' ? 1 : -1, 'keys');
    };
    addEventListener('keydown', listen);
    return () => removeEventListener('keydown', listen);
  }, []);

  const doing: Doing = {
    open: () => {},
    share: () => {
      const now = new URLSearchParams(shows);
      now.set('share', '');
      go(href(pathOf(item.id), now.toString()));
    },
    rename: () => setNaming(true),
    move: () => setMoving(true),
  };
  const choices: Choice[] = choicesFor(closed ? { ...item, closed: true } : item, doing)
    .filter((one) => one === '-' || one.id !== 'open')
    .map((one) => {
      if (one === '-') return one;
      if (one.id === 'trash') return { ...one, keys: '', ...(not && { not }), does: () => { one.does(); go(folder); } };
      return not && (one.id === 'rename' || one.id === 'move') ? { ...one, not } : one;
    });
  const openMenu = (e: { clientX: number; clientY: number; preventDefault: () => void }) => {
    if (getSelection()?.toString().trim()) return;
    e.preventDefault();
    setMenu({ x: e.clientX, y: e.clientY });
  };
  useEffect(() => {
    if (pretend !== 'menu') return;
    const button = document.querySelector('.file-more')?.getBoundingClientRect();
    if (button) setMenu({ x: button.left, y: button.bottom });
  }, []);

  /** Shows where a comment points, going back to that version if need be. */
  const choose = (id: string | null) => {
    setChosen(id);
    const thread = threads.find((one) => one.id === id);
    if (!thread) return;
    const then = versionFor(thread);
    if (then !== null) setBack(then === last ? null : then);
    if (!roomy && !sheet) setSheet(true);
    else if (roomy) setSide(true);
    requestAnimationFrame(() => document.querySelector(`mark[data-thread="${CSS.escape(thread.id)}"]`)?.scrollIntoView({ block: 'center', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' }));
  };
  const versionFor = (thread: Thread): number | null => {
    if (thread.seed !== undefined) return versions.findLastIndex((one) => one.look?.seed === thread.seed);
    if (thread.place && 'quote' in thread.place) {
      const { quote } = thread.place;
      const found = versions.findLastIndex((one) => one.text?.().includes(quote));
      return found < 0 ? null : found;
    }
    return null;
  };
  const write = (to: Place | null) => {
    flushSync(() => {
      setPlacing(false);
      setPlace(to);
      if (roomy) setSide(true);
      else setSheet(true);
    });
    composer.current?.focus();
  };
  const remark = (text: string) => ({ who: me, at: NOW, text, ...(offline && { waiting: true as const }) });

  const present = offline || past ? [] : ['dana', 'lee', 'claude', 'sam'].filter((id) => id !== me && user(id).now === item.id);
  const editing = item.id === 'brief' && present.includes('claude') ? 'claude' : undefined;

  const about: SideProps = {
    item, offline, threads, chosen, place, admins, composer,
    can,
    happened: activityOf(item, me, level === 'admin', offline),
    here: present,
    past: past ? at : null,
    olderThan: (thread) => {
      const then = versionFor(thread);
      const one = then === null || then === last ? undefined : versions[then];
      return one ? `On the version from ${day(one.at)}` : null;
    },
    onChoose: (id) => {
      if (!roomy) setSheet(false);
      choose(id);
    },
    onComment: (text) => {
      const look = shown?.look;
      const { id, undo } = comment(item, remark(text), { ...(place && { place }), ...(place && 'x' in place && look && { seed: look.seed }) });
      setPlace(null);
      setChosen(null);
      say(offline ? 'It goes out when you are back online' : 'Comment added', () => { undo(); setChosen((now) => (now === id ? null : now)); });
    },
    onReply: (id, text) => reply(item, id, remark(text)),
    onDone: (id) => {
      setChosen(null);
      say('Comment done', finish(item, id));
    },
    onPoint: item.kind === 'picture' && !loading ? () => { setSheet(false); setChosen(null); setPlacing(true); } : undefined,
    onUnplace: () => setPlace(null),
    onVersion: (to) => {
      setSheet(false);
      setBack(to === last ? null : to);
    },
    onShare: doing.share,
  };

  const talks = threads.filter((one) => !one.done).length;
  const canEdit = can && !closed && !missing && !loading && !fork && (item.kind === 'markdown' || item.kind === 'text');
  const plainView = closed || missing;
  const picture = !plainView && item.kind === 'picture' && shown?.look;
  const text = !plainView && !fork && shown?.text;
  const withSide = side && !plainView;

  const steppers = beside.length > 1 && (
    <span className="file-steps">
      <button type="button" className="icon" aria-label="Previous picture" disabled={spot <= 0} onClick={() => step(-1, 'Previous picture')}><ChevronLeft size={18} /></button>
      <span>{(spot + 1).toLocaleString('en')} of {beside.length.toLocaleString('en')}</span>
      <button type="button" className="icon" aria-label="Next picture" disabled={spot >= beside.length - 1} onClick={() => step(1, 'Next picture')}><ChevronRight size={18} /></button>
    </span>
  );
  const talk = phone && (
    <button type="button" className="file-talks" aria-label={`Comments and activity, ${count(talks, 'comment')}`} onClick={() => setSheet(true)}>
      <MessageSquare size={20} />{talks > 0 && <small>{talks}</small>}
    </button>
  );
  const history = !plainView && (fork ? talk && <div className="file-history-top">{talk}</div> : (
    <History
      versions={versions}
      at={at}
      offline={offline}
      not={not}
      end={talk || undefined}
      onAt={(to) => { setBack(to === last ? null : to); setPlacing(false); }}
      onBring={() => {
        if (!shown) return;
        const undo = bringBack(item, shown, me);
        setBack(null);
        say(`${item.name.length > 50 ? 'The file' : item.name} is back to ${day(shown.at)}, ${clock(shown.at)}`, undo);
      }}
    />
  ));

  return (
    <div className={`file${withSide ? ' with-side' : ''}${stepped ? ' still' : ''}`}>
      <div className={`file-main ${picture ? 'for-picture' : 'for-words'}`} onContextMenu={openMenu}>
        <div className="file-scroll" ref={scroller}>
          <header className="file-bar">
            <div className="file-feather" aria-hidden><i /><i /><i /></div>
            <a
              className="icon back"
              href={folder}
              aria-label={`Back to ${parent.name}`}
              onClick={(e) => { e.preventDefault(); go(folder, item.id); }}
            >
              <ArrowLeft size={18} />
            </a>
            {naming ? (
              <div className="path file-naming">
                <Naming
                  item={item}
                  onDone={(name) => {
                    setNaming(false);
                    if (!name || name === item.name) return;
                    edit(item.id, { name });
                    say(`Renamed to ${name}`, () => edit(item.id, { name: item.name }));
                  }}
                />
              </div>
            ) : <div className="file-name" {...hold}><PathBar item={item} /></div>}
            <div className="file-does">
              {!phone && steppers}
              {!closed && (
                <button type="button" className="share-faces" aria-label="Who has access" onClick={() => doing.share(item)}>
                  <Faces ids={people} size={26} here={present} />
                </button>
              )}
              <button
                type="button"
                className="icon file-more"
                aria-label={`More for ${item.name.slice(0, 60)}`}
                onClick={(e) => {
                  const box = e.currentTarget.getBoundingClientRect();
                  setMenu({ x: box.left, y: box.bottom });
                }}
              >
                <Ellipsis size={18} />
              </button>
              {!plainView && !phone && (
                <button
                  type="button"
                  className="icon file-talks"
                  aria-label={`Comments and activity, ${count(talks, 'comment')}`}
                  aria-pressed={roomy ? side : sheet}
                  onClick={() => (roomy ? setSide(!side) : setSheet(true))}
                >
                  <MessageSquare size={18} />{talks > 0 && <small>{talks}</small>}
                </button>
              )}
              {canEdit && (
                <button
                  type="button"
                  className="button main file-edit"
                  aria-label="Edit"
                  disabled={past}
                  onClick={() => go(href('/_/soon', 'what=The editor'))}
                >
                  <Pencil size={15} /><span>Edit</span>
                </button>
              )}
            </div>
          </header>

          {offline && (
            <p className="strip" role="status">
              <Diamond size={12} aria-hidden />
              <span><b>No connection.</b> {missing ? 'It was last checked at 10:14.' : 'This is how it looked at 10:14. Comments go out when you are back.'}</span>
            </p>
          )}
          {!plainView && fork && (
            <div className="strip file-fork" role="status">
              <Diamond size={12} aria-hidden />
              <span><b>Two versions, pick one.</b> You and {user(fork.theirs.by).name} both changed it while {device()} was offline. The other stays in the history.</span>
              {can && (
                <button
                  type="button"
                  className="quiet strong"
                  onClick={() => {
                    const dot = item.name.lastIndexOf('.');
                    const name = `${item.name.slice(0, dot)}, ${user(me).name}${item.name.slice(dot)}`;
                    say(`Yours is now ${name}, beside this one`, split(item, name));
                  }}
                >
                  Keep both
                </button>
              )}
            </div>
          )}

          {closed ? <NoAccess item={item} admins={admins || 'Dana'} />
            : missing ? <Missing item={item} />
            : picture ? (
              <div className="file-figure">
                {phone && steppers}
                <Picture
                  item={item}
                  look={picture}
                  threads={threads.filter((one) => !one.done && one.seed !== undefined && versionFor(one) === at)}
                  chosen={chosen}
                  draft={place && 'x' in place ? place : null}
                  placing={placing}
                  loading={loading}
                  zoomed={pretend === 'zoom' ? { x: 0.61, y: 0.56 } : undefined}
                  before={past ? undefined : nearby(-1)}
                  after={past ? undefined : nearby(1)}
                  onChoose={(id) => choose(chosen === id && roomy ? null : id)}
                  onPlace={(to) => {
                    setPlacing(false);
                    if (to) write(to);
                  }}
                  onMenu={setMenu}
                  onStep={(by) => step(by, 'keys')}
                />
                {!phone && history}
              </div>
            )
            : loading ? <Loading />
            : fork ? <Pick fork={fork} me={me} phone={phone} not={not} onPick={(which) => {
              const other = fork[which === 'mine' ? 'theirs' : 'mine'];
              say(`Kept ${which === 'mine' ? 'yours' : `${user(fork.theirs.by).name}'s`}. ${other.by === me ? 'Yours' : `${user(other.by).name}'s`} is in the history.`, pick(item, which));
            }} />
            : text ? (
              <Page
                text={text()}
                before={past ? (versions[at - 1]?.text?.() ?? '') : undefined}
                code={item.kind === 'text'}
                threads={past ? [] : threads.filter((one) => !one.done)}
                chosen={chosen}
                live={editing}
                onChoose={choose}
                draft={place}
                onQuote={can ? (quote, line) => { setChosen(null); write({ quote, line }); } : undefined}
              />
            )
            : <NoPreview item={item} />}
        </div>
        {editing && !loading && <Elsewhere who={editing} scroller={scroller} />}
        {history && (phone || !picture) && (
          <div className="file-dock">
            <div className="file-feather up" aria-hidden><i /><i /><i /></div>
            {history}
          </div>
        )}
      </div>

      {withSide && roomy && <aside className="preview file-side" aria-label="Comments and activity"><Side {...about} /></aside>}
      {!roomy && (
        <Overlay title="Comments" open={sheet} focus={place ? composer : undefined} onClose={() => setSheet(false)}>
          <div className="preview file-side"><Side {...about} /></div>
        </Overlay>
      )}
      <Menu at={menu} choices={choices} label={item.name} path={pathOf(item.id)} onClose={() => setMenu(null)} />
      <Move item={moving ? item : null} onClose={() => setMoving(false)} />
    </div>
  );
}

/** Says that someone is typing, when that part of the page is out of sight. */
function Elsewhere({ who, scroller }: { who: string; scroller: RefObject<HTMLDivElement | null> }) {
  const [where, setWhere] = useState<'above' | 'below' | null>(null);
  useEffect(() => {
    const caret = scroller.current?.querySelector('[data-caret]');
    if (!caret) return;
    const watch = new IntersectionObserver(([one]) => {
      if (one) setWhere(one.isIntersecting ? null : one.boundingClientRect.top < 200 ? 'above' : 'below');
    }, { root: scroller.current, rootMargin: '-64px 0px -110px' });
    watch.observe(caret);
    return () => watch.disconnect();
  }, [scroller]);
  if (!where) return null;
  const Arrow = where === 'above' ? ArrowUp : ArrowDown;
  return (
    <button
      type="button"
      className="file-elsewhere glass"
      onClick={() => scroller.current?.querySelector('[data-caret]')?.scrollIntoView({ block: 'center', behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' })}
    >
      <Face id={who} size={20} />{user(who).name} is writing {where}<Arrow size={15} />
    </button>
  );
}

function Message({ lead, children }: { lead: string; children: ReactNode }) {
  return <div className="message file-message"><p className="lead">{lead}</p>{children}</div>;
}

function NoAccess({ item, admins }: { item: Item; admins: string }) {
  return (
    <Message lead={`You cannot open ${item.name}`}>
      <p>{admins} decides who can. Asking sends one notice, however often you press it.</p>
      <button type="button" className="button main" onClick={() => ask(item)}><KeyRound size={16} />Ask for access</button>
    </Message>
  );
}

function Missing({ item }: { item: Item }) {
  return (
    <Message lead={`${item.name} is not on ${device()}`}>
      <p>It opens when you are back online. To have it with you next time, choose <b className="with-mark"><Where sync="always" />Always sync</b> while you are connected.</p>
    </Message>
  );
}

const APPS: Partial<Record<Item['kind'], string>> = { event: 'Calendar', message: 'Mail' };

function NoPreview({ item }: { item: Item }) {
  const app = APPS[item.kind];
  return (
    <div className="message file-message file-blank">
      <KindIcon item={item} size={52} />
      <p className="lead">{app ? `This opens in ${app}` : `No preview for ${item.kind === 'pdf' ? 'PDFs' : KIND[item.kind].toLowerCase()} yet`}</p>
      {!app && <p>It opens in whatever {device()} uses for them.</p>}
      {app
        ? <a className="button main" href={href('/_/soon', `what=${app}`)}>Open in {app}</a>
        : <button type="button" className="button main" onClick={() => say(`Opening it on ${device()}`)}><ExternalLink size={16} />Open on {device()}</button>}
    </div>
  );
}

function Loading() {
  return (
    <div className="file-page file-loading" role="status" aria-label="Loading">
      <i className="big" />
      {[94, 88, 61, 0, 97, 82, 90, 40, 0, 85, 92, 58].map((width, i) => <i key={i} style={{ width: `${width}%` }} />)}
    </div>
  );
}

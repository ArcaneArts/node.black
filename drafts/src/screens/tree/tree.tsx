import { ArrowLeft, Diamond, Ellipsis, KeyRound, LayoutGrid, PanelRight, Plus, Rows3 } from 'lucide-react';
import { type DragEvent, useEffect, useMemo, useRef, useState } from 'react';
import { ME } from '../../data/people.ts';
import { NOW, size } from '../../data/time.ts';
import type { Item } from '../../data/types.ts';
import { create, edit, find, get, inside, pathOf, sharesOn, useStore } from '../../shared/store.ts';
import { device, Faces, Where } from '../../shared/marks.tsx';
import { useMedia } from '../../shared/media.ts';
import { type At, type Choice, Menu } from '../../shared/menu.tsx';
import { go, href, usePlace } from '../../shared/router.ts';
import { say } from '../../shared/toast.tsx';
import { addingTo, ask, choicesFor, type Doing, remove } from '../../shared/choices.ts';
import { Grid } from './grid.tsx';
import { List, type ListProps } from './list.tsx';
import { Move } from '../../shared/move.tsx';
import { PathBar } from '../../shared/path-bar.tsx';
import { Preview } from './preview.tsx';
import { rowsOf, type Sort } from './rows.ts';

/** What someone left behind in a folder, for when they come back. */
interface Left {
  picked: string | null;
  open: ReadonlySet<string>;
  /** Null to scroll to whatever is chosen. */
  scroll: number | null;
}
const left = new Map<string, Left>([
  ['root', { picked: null, open: new Set(['projects', 'api', 'users']), scroll: 0 }],
]);
const leftIn = (id: string): Left => left.get(id) ?? { picked: null, open: new Set(), scroll: 0 };

/** Makes a folder open at one of its things, after moving through its files. */
export const returnTo = (folder: string, id: string) => left.set(folder, { ...leftIn(folder), picked: id, scroll: null });

const NONE: ReadonlySet<string> = new Set();
let made = 0;

export function Tree({ item }: { item: Item }) {
  const version = useStore();
  const { shows } = usePlace();
  const pretend = shows.get('case');
  const offline = pretend === 'offline';
  const loading = pretend === 'loading';

  const asked = shows.get('pick');
  const [picked, setPicked] = useState(asked ? (inside(item.id).find((one) => one.name === asked)?.id ?? null) : leftIn(item.id).picked);
  const [open, setOpen] = useState(leftIn(item.id).open);
  const [sort, setSort] = useState<Sort>({ by: 'name', down: false });
  const [menu, setMenu] = useState<{ at: At; choices: Choice[]; label: string; on: string | null; path?: string } | null>(null);
  const [naming, setNaming] = useState<string | null>(null);
  const [moving, setMoving] = useState<string | null>(null);
  const [dropOn, setDropOn] = useState<string | null>(pretend === 'drop' ? 'boathouse' : null);
  const [side, setSide] = useState(true);
  const [as, setAs] = useState<'rows' | 'pictures'>(() => {
    const wish = shows.get('as');
    if (wish === 'rows' || wish === 'pictures') return wish;
    const all = inside(item.id);
    return all.length > 0 && all.filter((one) => one.kind === 'picture').length > all.length * 0.8 ? 'pictures' : 'rows';
  });
  const scroller = useRef<HTMLDivElement>(null);
  const files = useRef<HTMLInputElement>(null);

  const phone = useMedia('(max-width: 699px)');
  const wide = phone || as === 'pictures' ? NONE : open;
  const rows = useMemo(() => rowsOf(item.id, wide, sort), [item.id, wide, sort, version]);
  const chosen = picked ? find(picked) : undefined;

  useEffect(() => {
    const { scroll } = leftIn(item.id);
    if (scroller.current && scroll !== null) scroller.current.scrollTop = scroll;
  }, [item.id]);
  useEffect(() => {
    if (pretend !== 'menu' || !chosen) return;
    const spot = document.querySelector('[aria-selected=true] .label')?.getBoundingClientRect();
    if (spot) setMenu({ at: { x: spot.left + 60, y: spot.top + 20 }, choices: choicesFor(chosen, doing), label: chosen.name, on: chosen.id, path: pathOf(chosen.id) });
  }, []);
  const leave = () => left.set(item.id, { picked, open, scroll: scroller.current?.scrollTop ?? 0 });

  const doing: Doing = {
    open: (one) => {
      leave();
      go(href(pathOf(one.id), offline ? 'case=offline' : ''), one.id);
    },
    share: (one) => {
      leave();
      go(href(pathOf(item.id), one.id === item.id ? 'share' : `share=${encodeURIComponent(pathOf(one.id))}`));
    },
    rename: (one) => {
      setAs('rows');
      setNaming(one.id);
    },
    move: (one) => setMoving(one.id),
  };

  const add = (into: Item, file: Pick<Item, 'name' | 'kind' | 'bytes'>): Item => {
    const taken = new Set(inside(into.id).map((one) => one.name));
    const dot = file.name.lastIndexOf('.');
    const [stem, end] = dot > 0 ? [file.name.slice(0, dot), file.name.slice(dot)] : [file.name, ''];
    let name = file.name;
    for (let n = 2; taken.has(name); n++) name = `${stem} ${n}${end}`;
    const fresh: Item = { ...file, name, id: `new-${made++}`, parent: into.id, by: ME, at: NOW, sync: into.sync === 'always' ? 'always' : 'here' };
    create(fresh);
    return fresh;
  };
  const make = (kind: 'folder' | 'markdown') => {
    const fresh = add(item, { name: kind === 'folder' ? 'new folder' : 'untitled.md', kind, bytes: 0 });
    setAs('rows');
    setPicked(fresh.id);
    setNaming(fresh.id);
  };
  const send = (into: Item, list: FileList) => {
    for (const file of list) {
      const picture = file.type.startsWith('image/');
      upload(add(into, { name: file.name, kind: picture ? 'picture' : file.name.endsWith('.md') ? 'markdown' : 'text', bytes: file.size }));
    }
    if (into.id !== item.id) setOpen((now) => new Set(now).add(into.id));
  };

  const over = (e: DragEvent) => {
    if (!e.dataTransfer.types.includes('Files')) return;
    e.preventDefault();
    const row = e.target instanceof Element ? e.target.closest('[data-drop]') : null;
    setDropOn(row?.getAttribute('data-drop') ?? item.id);
  };

  const people = sharesOn(item.id).map((one) => one.who);
  const target = dropOn ? get(dropOn) : null;

  const pictures = as === 'pictures';
  const placeChoices: Choice[] = [
    ...choicesFor(item, doing).filter((one) => one === '-' || one.id !== 'open'),
    ...(rows.length === 0 ? [] : [
      '-' as const,
      {
        id: 'as', label: pictures ? 'Show as a list' : 'Show as pictures', icon: pictures ? Rows3 : LayoutGrid,
        command: `nbk list ${pathOf(item.id)}`, does: () => setAs(pictures ? 'rows' : 'pictures'),
      },
    ]),
  ];
  const list: ListProps = {
    rows,
    open: wide,
    picked,
    menuOn: menu?.on ?? null,
    naming,
    target: target && target.id !== item.id ? target.id : null,
    offline,
    sort,
    scroller,
    onSort: (by) => setSort((now) => ({ by, down: now.by === by ? !now.down : by !== 'name' })),
    onPick: setPicked,
    onOpen: doing.open,
    onExpand: (id, expand) => setOpen((now) => {
      const next = new Set(now);
      if (expand) next.add(id);
      else next.delete(id);
      return next;
    }),
    onMenu: (one, at) => {
      setPicked(one.id);
      setMenu({ at, choices: choicesFor(one, doing), label: one.name, on: one.id, path: pathOf(one.id) });
    },
    onRename: (one) => one.kind !== 'person' && one.kind !== 'avatar' && !one.closed && doing.rename(one),
    onRemove: remove,
    onNamed: (one, name) => {
      setNaming(null);
      if (!name || name === one.name) return;
      edit(one.id, { name });
      if (!one.id.startsWith('new-')) say(`Renamed to ${name}`, () => edit(one.id, { name: one.name }));
    },
  };
  const Shown = pictures ? Grid : List;
  const missing = offline && item.sync === 'online';

  return (
    <div
      className={`screen tree${side ? ' with-side' : ''}`}
      onDragEnter={over}
      onDragOver={over}
      onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget instanceof Node ? e.relatedTarget : null) && setDropOn(null)}
      onDrop={(e) => {
        if (!target) return;
        e.preventDefault();
        send(target, e.dataTransfer.files);
        setDropOn(null);
      }}
    >
      <div
        className="scroll"
        ref={scroller}
        onScroll={(e) => e.currentTarget.toggleAttribute('data-over', e.currentTarget.scrollTop > 1)}
        onContextMenu={(e) => {
          e.preventDefault();
          setMenu({ at: { x: e.clientX, y: e.clientY }, choices: placeChoices, label: item.name, on: null, path: pathOf(item.id) });
        }}
      >
        <header className="bar">
          <div className="feather" aria-hidden><i /><i /><i /></div>
          {item.parent && (
            <a
              className="icon back"
              href={href(pathOf(item.parent))}
              aria-label={`Back to ${get(item.parent).name}`}
              onClick={(e) => { e.preventDefault(); leave(); go(href(pathOf(item.parent ?? 'root')), item.id); }}
            >
              <ArrowLeft size={18} />
            </a>
          )}
          <PathBar item={item} />
          <div className="bar-does">
            {!item.closed && (
              <button type="button" className="share-faces" aria-label="Who has access" onClick={() => doing.share(item)}>
                <Faces ids={people} size={26} />
              </button>
            )}
            <button
              type="button"
              className="icon"
              aria-label={`More for ${item.name.slice(0, 60)}`}
              onClick={(e) => {
                const spot = e.currentTarget.getBoundingClientRect();
                setMenu({ at: { x: spot.left, y: spot.bottom }, choices: placeChoices, label: item.name, on: null, path: pathOf(item.id) });
              }}
            >
              <Ellipsis size={18} />
            </button>
            {!item.closed && rows.length > 0 && (
              <button
                type="button"
                className="icon as"
                aria-label={pictures ? 'Show as a list' : 'Show as pictures'}
                onClick={() => setAs(pictures ? 'rows' : 'pictures')}
              >
                {pictures ? <Rows3 size={18} /> : <LayoutGrid size={18} />}
              </button>
            )}
            {!item.closed && (
              <button type="button" className="icon side-toggle" aria-label="Preview" aria-pressed={side} onClick={() => setSide(!side)}>
                <PanelRight size={18} />
              </button>
            )}
            {!item.closed && (
              <button
                type="button"
                className="button main"
                aria-label="Add"
                onClick={(e) => {
                  const spot = e.currentTarget.getBoundingClientRect();
                  const does = { folder: () => make('folder'), document: () => make('markdown'), upload: () => files.current?.click() };
                  setMenu({ at: { x: spot.left, y: spot.bottom }, choices: addingTo(item, does), label: 'Add', on: null });
                }}
              >
                <Plus size={16} /><span>Add</span>
              </button>
            )}
          </div>
        </header>

        {offline && (
          <p className="strip" role="status">
            <Diamond size={12} aria-hidden />
            <span><b>No connection.</b> This is how it looked at 10:14. One file goes out when you are back.</span>
          </p>
        )}

        {item.closed ? <NoAccess item={item} /> : missing ? <Missing item={item} /> : loading ? <Loading /> : rows.length === 0 ? <Empty item={item} onAdd={() => files.current?.click()} /> : (
          <Shown {...list} />
        )}
      </div>

      {side && !item.closed && !loading && !missing && (
        <Preview item={chosen ?? item} isPlace={!chosen} offline={offline} onOpen={doing.open} onShare={doing.share} />
      )}

      {target && (
        <div className="drop-note glass" role="status">
          Drop to add to <b>{pathOf(target.id)}</b>
        </div>
      )}
      <Menu at={menu?.at ?? null} choices={menu?.choices ?? []} label={menu?.label ?? ''} path={menu?.path} onClose={() => setMenu(null)} />
      <Move item={moving ? get(moving) : null} onClose={() => setMoving(null)} />
      <input ref={files} type="file" multiple hidden onChange={(e) => { if (e.target.files) send(item, e.target.files); e.target.value = ''; }} />
    </div>
  );
}

/** Pretends to send a file. */
function upload(item: Item) {
  let done = 0;
  const step = () => {
    done += 0.06;
    if (!find(item.id)) return;
    if (done >= 1) return edit(item.id, { live: undefined });
    edit(item.id, { live: { tone: 'moving', text: `Sending, ${Math.round(done * 100)}% of ${size(item.bytes)}`, progress: done } });
    setTimeout(step, 140);
  };
  step();
}

function NoAccess({ item }: { item: Item }) {
  return (
    <div className="message">
      <p className="lead">You cannot open {item.name}</p>
      <p>Dana decides who can. Asking sends one notice, however often you press it.</p>
      <button type="button" className="button main" onClick={() => ask(item)}><KeyRound size={16} />Ask for access</button>
    </div>
  );
}

function Missing({ item }: { item: Item }) {
  return (
    <div className="message">
      <p className="lead">{item.name} is not on {device()}</p>
      <p>It opens when you are back online. To have it with you next time, choose <b className="with-mark"><Where sync="always" />Always sync</b> while you are connected.</p>
    </div>
  );
}

function Empty({ item, onAdd }: { item: Item; onAdd: () => void }) {
  return (
    <div className="message">
      <p className="lead">Nothing in {item.name} yet</p>
      <p>{innerWidth < 700 ? 'Pick some files to start.' : 'Drop files anywhere in this window, or pick some.'}</p>
      <button type="button" className="button" onClick={onAdd}><Plus size={16} />Files from {device()}</button>
    </div>
  );
}

function Loading() {
  return (
    <div className="loading" role="status" aria-label="Loading">
      {[62, 38, 51, 44, 70, 33, 56, 47].map((width, i) => <p key={i}><i /><span style={{ width: `${width}%` }} /></p>)}
    </div>
  );
}


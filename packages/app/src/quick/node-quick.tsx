// A quick look at one node: Space in any list of them. The frame says what it is and
// what can be done with it, and the driver fills it. It is asked for as whoever looks,
// so it shows what the page would show to them, and never more.

import { type Entry, Problem, TOP, Unreachable, useAsk, useNode } from '@node-black/client';
import { Act, type Action, type Acts, Broken, Caught, closeLook, Embed, hasRow, Loading, NotHere, Nothing, QuickLook, QuickPage, size } from '@node-black/ui';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { useOfNode, Within } from '../embed/embed.tsx';
import { useNodeActs } from '../node-acts.tsx';
import { Meanwhile } from '../later.tsx';
import { Closed } from '../node-screen.tsx';
import { go } from '../route.ts';
import { isMade, load, useAddress, useKinds } from '../setup.tsx';
import { bytesOf } from '../tree/rows.ts';
import { FolderQuick } from './folder-quick.tsx';

/** For the `quick` of a list: `quick={quickNode}`. Nothing for a row that stands for
 * nothing. */
export const quickNode = (node: Entry | undefined): ReactNode => node && <NodeQuick node={node} />;
/** The same for a list that only has the ref. */
export const quickRef = (ref: string): ReactNode => <AtRef at={ref} />;

function AtRef({ at }: { at: string }) {
  const { data, error } = useNode(at);
  if (data) return <NodeQuick node={data} />;
  return <QuickLook name={error ? 'Not here' : 'Loading'} on={at}><QuickPage>{error ? <Nothing title="It is not here any more">It was removed, or it is in a folder you cannot open.</Nothing> : <Loading />}</QuickPage></QuickLook>;
}

/** Somebody who holds an arrow key goes past most of them. */
const PAST = 260;
const RESTS = 130;
/** Whether they have stopped at this one. The first is there at once. */
function useRested(ref: string): boolean {
  const last = useRef({ ref, at: -Infinity });
  const [rested, setRested] = useState(ref);
  const quick = last.current.ref !== ref && performance.now() - last.current.at < PAST;
  useEffect(() => {
    last.current = { ref, at: performance.now() };
    const timer = setTimeout(() => setRested(ref), quick ? RESTS : 0);
    return () => clearTimeout(timer);
  }, [ref]);
  return rested === ref || !quick;
}

const CLOSED: ReadonlySet<string> = new Set(['no_access', 'not_found']);
const find = (all: Acts<Entry>, id: string) => all.find((one): one is Action<Entry> => one !== '-' && one.id === id);

export function NodeQuick({ node: chosen, acts: given }: {
  node: Entry;
  /** What can be done with it here, if that is something else than usual, such as in
   * the trash. */
  acts?: Acts<Entry>;
}) {
  // Of a link, people want to see what it leads to.
  const { data, error } = useNode(isMade(chosen) && chosen.level !== null ? (chosen.link ?? chosen.ref) : null);
  // Their access may end while they look.
  const gone = error instanceof Problem && CLOSED.has(error.wrong.error);
  const node: Entry = gone ? { ...chosen, level: null } : (data ?? chosen);
  // What is done with a link is done with the link, as in the list, and not with what
  // it leads to.
  const on = chosen.link ? chosen : node;
  const address = useAddress();
  const { leadOf, nameOf, nowOf, shut } = useKinds();
  const closed = shut(node);
  const { data: status } = useAsk('get_status', closed || !isMade(node) || node.ref.includes('/') ? null : { ref: node.ref });
  const usual = useNodeActs();
  const acts = useMemo(() => (given ?? usual).map((one) => (one === '-' || one.id !== 'node.rename' ? one : {
    // The name is typed in the list, or on its page where a list has no room for that.
    ...one, does: (it: Entry) => { closeLook(); if (!hasRow(it.ref)) go(address(it)); one.does(it); },
  })), [given, usual, address]);
  const [opens, share] = [find(acts, 'node.open') ?? find(acts, 'trash.open'), find(acts, 'node.share')];
  const bytes = closed ? null : bytesOf(node);
  const live = closed ? undefined : nowOf(node, status);
  const rested = useRested(node.ref);
  return (
    <QuickLook
      name={chosen.name} lead={leadOf(node)} live={live?.tone === 'quiet' ? undefined : live} on={on}
      note={closed ? 'No access' : [chosen.link ? `Link to ${nameOf(node).toLowerCase()}` : nameOf(node), bytes ? size(bytes) : '', live?.tone === 'quiet' ? live.text : ''].filter(Boolean).join(', ')}
      acts={acts} does={!closed && isMade(node) && <>{opens && <Act do={opens} on={on} />}{share && node.ref !== TOP && <Act quiet do={share} on={on} />}</>}
    >
      {!rested ? <Waiting /> : (
        <Caught key={node.ref} broken={(wrong, again) => <QuickPage><Broken wrong={wrong} again={again} /></QuickPage>}>
          <Meanwhile value={WAITING}>
            {closed ? <QuickPage><Closed node={node} /></QuickPage>
              : !isMade(node) ? <QuickPage><Nothing title="It is still on its way">Once it is there, you can look at it.</Nothing></QuickPage>
              : chosen.link && !data ? (error ? <QuickPage>{error instanceof Unreachable ? <NotHere name={chosen.name} /> : <Nothing title={`${chosen.name} cannot be shown right now`}>{error.message}</Nothing>}</QuickPage> : <Waiting />)
              : <Within of={node.ref}><What node={node} /></Within>}
          </Meanwhile>
        </Caught>
      )}
    </QuickLook>
  );
}

const Waiting = () => <QuickPage><Loading /></QuickPage>;
const WAITING = <Waiting />;

/** What its driver shows, or what there is for every kind. */
function What({ node }: { node: Entry }) {
  const { web, nameOf } = useKinds();
  const { quick, embed, look } = web(node.kind) ?? {};
  if (quick) {
    const Own = load(quick);
    return <Own node={node} />;
  }
  if (node.holds_nodes) return <FolderQuick node={node} />;
  if (embed) {
    const Own = load(embed);
    return <QuickPage room="reading"><Own node={node} path={undefined} part={undefined} /></QuickPage>;
  }
  return <QuickPage room="reading">{look ? <Small node={node} /> : <Nothing title={`${nameOf(node)} cannot be shown here yet`}>Open it to see what is in it.</Nothing>}</QuickPage>;
}

/** The look beside a list, with its name and what is going on. */
function Small({ node }: { node: Entry }) {
  const { web } = useKinds();
  const of = useOfNode(node);
  const look = web(node.kind)?.look;
  if (!look) return null;
  const Own = load(look);
  return <Embed {...of}><Own node={node} /></Embed>;
}

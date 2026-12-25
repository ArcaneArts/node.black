// Who can open something, and where that comes from. It opens over whatever is
// being shared, from `?share` in the address.

import { type Access, type Entry, type Has, type Level, Problem, type Share, targetOf, TOP, useAsk, useDo, useGoing, useList, useNode, type User } from '@node-black/client';
import { Act, ActRow, Code, Dialog, Find, Go, Heading, List, listed, Loading, Nothing, OneOf, PickTime, quoted, type Row, say, Section, Strip, Strong, Switch, Text, useWidth, useWords } from '@node-black/ui';
import { KeyRound, UserRoundPlus } from 'lucide-react';
import { Activity, useMemo, useRef, useState } from 'react';
import { useClosed } from '../closed.ts';
import { toPath } from '../route.ts';
import { useKinds, useMe } from '../setup.tsx';
import { LinkList, MakeLink } from './links.tsx';
import { called, LEVEL, letIn, levelsFor, RANK } from './words.ts';

const DAY = 86_400_000;

export function Sharing({ target, onClose }: { target: string; onClose: () => void }) {
  const { data: found, error } = useNode(target || null);
  const unknown = useClosed(error instanceof Problem && error.wrong.error === 'no_access' ? target : null);
  const node = found ?? unknown;
  const { data: access } = useAsk('get_access', node && node.level !== null ? { ref: node.ref } : null);
  const me = useMe();
  const { leadOf } = useKinds();
  const act = useDo();
  const mine = access?.users.find((one) => one.user.id === me?.user.id);
  const admin = mine?.level === 'admin';
  const closed = node?.level === null;
  const phone = useWidth() === 'phone';
  const { online } = useGoing();
  const [editing, setEditing] = useState<string | null>(null);
  const person = phone && online && admin ? access?.users.find((one) => one.user.id === editing) : undefined;
  /** What was done while this was open, for one Undo at the end. */
  const undos = useRef<(() => void)[]>([]);
  const close = () => {
    const all = undos.current;
    onClose();
    if (all.length > 0 && node) say(all.length === 1 ? `Access to ${called(node)} was changed` : `${all.length} changes to who has access`, () => { for (const undo of all.toReversed()) undo(); });
  };
  if (error && !(error instanceof Problem && error.wrong.error === 'no_access')) return <Dialog title="Sharing" onClose={onClose}><Nothing title="It is not there any more" /></Dialog>;
  if (!node || !(access || closed)) return <Dialog title="Sharing" onClose={onClose}><Loading /></Dialog>;
  return (
    <Dialog
      title={person ? `${person.user.name}’s access to ${node.name}` : admin ? `Share ${node.name}` : `Who can open ${node.name}`}
      lead={leadOf(node)} onClose={close} onBack={person ? () => setEditing(null) : undefined}
    >
      {closed || !access || !mine ? (
        <>
          <Text quiet>You cannot open {called(node)}, so you cannot see who can. Whoever decides gets one notice when you ask.</Text>
          <ActRow><Act main do={{ label: 'Ask for access', icon: KeyRound, does: () => { act('ask_access', { ref: node.ref }); say('Asked'); onClose(); } }} /></ActRow>
        </>
      ) : <Panel person={person} onEdit={phone ? setEditing : undefined} node={node} access={access} me={me?.user.id ?? ''} admin={admin} onDid={(undo) => undos.current.push(undo)} />}
    </Dialog>
  );
}

function Panel({ node, access, me, admin, person, onEdit, onDid }: {
  node: Entry;
  access: Access;
  me: string;
  admin: boolean;
  person: Has | undefined;
  onEdit: ((id: string) => void) | undefined;
  onDid: (undo: () => void) => void;
}) {
  const act = useDo();
  const { online } = useGoing();
  const { ago } = useWords();
  const { items: users } = useList('users', {});
  const [text, setText] = useState('');
  const [adding, setAdding] = useState<{ user: Pick<User, 'id' | 'name' | 'avatar'>; level: Level } | null>(null);
  const edits = admin && online;
  const [linking, setLinking] = useState(false);
  const { web } = useKinds();
  // What a stranger would find empty is not offered. The top is everything there is.
  const opens = node.ref !== TOP && node.kind !== 'user' && (node.holds_nodes || web(node.kind)?.opened !== undefined);
  const open = useMemo(() => new Set(access.users.map((one) => one.user.id)), [access]);
  const like = text.trim().toLowerCase();
  const fits = (name: string) => name.toLowerCase().split(' ').some((_, i, all) => all.slice(i).join(' ').startsWith(like));

  const give = (user: string, share: Share | null) => onDid(share ? act('share', { ref: node.ref, user, ...share }).undo : act('unshare', { ref: node.ref, user }).undo);

  if (linking) return <MakeLink node={node} onClose={() => setLinking(false)} />;
  if (adding) {
    return (
      <Adding
        node={node} user={adding.user} start={adding.level} open={open}
        onCancel={() => setAdding(null)} onShare={(share) => { give(adding.user.id, share); setAdding(null); setText(''); }}
      />
    );
  }

  const rowOf = (one: Has, from?: string): Row & { has: Has } => ({
    id: one.user.id, face: one.user.id, name: one.user.name, aside: one.user.id === me ? 'You' : undefined, has: one,
    note: one.owner ? `This is ${one.user.id === me ? 'your' : 'their'} own folder` : [
      one.here?.until ? `Ends ${ago(one.here.until)}` : one.here?.only_here ? 'Only this folder' : from,
      one.connects.length > 0 && `${listed(one.connects.map((each) => each.name), { most: 2 })} can connect AIs`,
    ].filter(Boolean).join(' · ') || undefined,
    end: LEVEL[one.level],
  });
  // Admins first, then whatever is unusual, because a long list only shows its
  // first few.
  const weigh = (one: Has) => (one.owner ? 9 : one.level === 'admin' ? 8 : RANK[one.level] + (one.here?.until || one.here?.only_here || one.user.avatar ? 4 : 0));
  const shown = access.users.filter((one) => fits(one.user.name)).toSorted((a, b) => weigh(b) - weigh(a) || a.user.name.localeCompare(b.user.name));
  const here = shown.filter((one) => one.owner || (one.here && (!one.above || RANK[one.here.level] >= RANK[one.above.share.level])));
  const above = shown.filter((one) => !here.includes(one));
  // The nearest folder first.
  const far = (ref: string) => node.above.findIndex((one) => one.ref === ref);
  const folders = [...new Map(above.map((one) => [one.above?.from?.ref ?? '', one.above?.from?.name ?? 'a folder above'])).entries()].toSorted(([a], [b]) => far(b) - far(a));
  const others = like ? users.filter((one) => !open.has(one.id) && fits(one.name)) : [];
  const card = (row: Row & { has: Has }) => (
    <Card node={node} has={row.has} me={me} admins={access.users.filter((one) => one.level === 'admin').length} open={open} onGive={(share) => give(row.id, share)} />
  );
  const people = (rows: (Row & { has: Has })[], label: string) => (
    <List<Row & { has: Has }> label={label} rows={rows} {...(edits && (onEdit ? { onOpen: (row) => onEdit(row.id) } : { unfold: card }))} />
  );

  const list = (
    <>
      {!online && <Strip title="No connection.">{admin ? 'Who has access can only be changed while you are connected.' : 'It may have changed since.'}</Strip>}
      {edits ? <Find label="Add or find someone" icon={UserRoundPlus} value={text} onFind={setText} /> : online && !admin && <Asking node={node} access={access} me={me} />}
      {edits && access.asked.length > 0 && !like && (
        <Section title="Asked for access" quiet>
          <List
            label="Asked for access"
            rows={access.asked.map((one): Row => ({ id: one.user.id, face: one.user.id, name: one.user.name, note: `Wants ${LEVEL[one.level]}${one.times > 1 ? `, tried ${one.times} times` : ''}, ${ago(one.at)}` }))}
            acts={[{ id: 'asked.no', label: 'Say no', does: (row: Row) => { act('refuse_access', { ref: node.ref, user: row.id }); } }]}
            onOpen={(row) => { const one = access.asked.find((each) => each.user.id === row.id); if (one) setAdding({ user: one.user, level: one.level }); }}
          />
        </Section>
      )}
      {others.length > 0 && (
        <Section title="Not here yet" quiet>
          <List label="Not here yet" few={6} rows={others.map((one): Row => ({ id: one.id, face: one.id, name: one.name, note: one.state === 'off' ? 'Their account is turned off' : access.kept_out.some((out) => out.user.id === one.id) ? 'Kept out, since this has its own list' : undefined, dim: one.state === 'off', end: one.state === 'off' ? undefined : 'Add' }))} onOpen={(row) => { const user = users.find((one) => one.id === row.id); if (user && user.state !== 'off') setAdding({ user, level: 'read' }); }} />
        </Section>
      )}
      {here.length > 0 && <Section {...(node.ref !== TOP && { title: like ? 'Can open it' : 'Added here' })} quiet>{people(here.map((one) => rowOf(one)), 'Added here')}</Section>}
      {!like && node.holds_nodes && node.ref !== TOP && node.kind !== 'user' && (edits || access.limited) && (
        <Section>
          {edits ? (
            <Switch name="People from above" note={access.limited ? 'Kept out, except Admins' : `Everyone with access to ${node.above.at(-1)?.name ?? 'the folder it is in'}`} on={!access.limited} onSwitch={(on) => onDid(act('limit', { ref: node.ref, on: !on }).undo)} />
          ) : <Text quiet>This has its own list. Only Admins get in from above.</Text>}
        </Section>
      )}
      {folders.map(([ref, name]) => (
        <Section key={ref} title={`From ${name}`} quiet {...(ref && { act: <Go quiet to={`${toPath('/')}?share=${ref}`}>Open its list</Go> })}>
          {people(above.filter((one) => (one.above?.from?.ref ?? '') === ref).map((one) => rowOf(one)), `From ${name}`)}
        </Section>
      ))}
      {!like && admin && <LinkList node={node} access={access} me={me} onMake={online && opens ? () => setLinking(true) : undefined} />}
      {!like && edits && access.kept_out.length > 0 && (
        <Section title="Kept out" quiet>
          <List label="Kept out" rows={access.kept_out.map((one): Row => ({ id: one.user.id, face: one.user.id, name: one.user.name, dim: true, note: `${LEVEL[one.level]} on ${one.above?.from?.name ?? 'a folder above'} stops here`, end: 'Add' }))} onOpen={(row) => { const one = access.kept_out.find((each) => each.user.id === row.id); if (one) setAdding({ user: one.user, level: one.level }); }} />
        </Section>
      )}
      {like && shown.length + others.length === 0 && <Text quiet>Nobody here is called "{text.trim()}". Whoever manages users can invite someone new.</Text>}
    </>
  );
  // Keep expanded lists and the search field intact while editing on a phone.
  return (
    <>
      {person && card(rowOf(person))}
      <Activity mode={person ? 'hidden' : 'visible'}>{list}</Activity>
    </>
  );
}

/** For someone who can look and not change: what they have, and who decides. */
function Asking({ node, access, me }: { node: Entry; access: Access; me: string }) {
  const act = useDo();
  const [asked, setAsked] = useState(false);
  const admins = access.users.filter((one) => one.level === 'admin').map((one) => one.user.name);
  const mine = access.users.find((one) => one.user.id === me);
  return (
    <Strip tone="quiet" title={`${listed(admins, { most: 3 })} ${admins.length === 1 ? 'decides' : 'decide'} who can open this.`} {...(mine?.level === 'read' && !asked && { act: { label: 'Ask for Write', does: () => { setAsked(true); act('ask_access', { ref: node.ref, level: 'write' }); say('Asked'); } } })}>
      You have {mine ? LEVEL[mine.level] : 'no access'}.
    </Strip>
  );
}

/** Whoever can connect an AI to an avatar sees what it sees. */
function Connects({ has, node, open }: { has: Pick<Has, 'user'> & { connects: Has['connects'] | undefined }; node: Entry; open: ReadonlySet<string> }) {
  if (!has.user.avatar) return null;
  // Not being told who is no reason to say that nobody can.
  if (!has.connects) return <Strip tone="attention">Whoever is Admin of {has.user.name} can connect AIs to it, and see whatever it sees.</Strip>;
  const all = has.connects.map((one) => one.name);
  const fresh = letIn(has as Has, open);
  return (
    <Strip tone={fresh.length > 0 ? 'attention' : 'quiet'} who={has.connects.map((one) => one.id)}>
      {all.length > 0 ? `${listed(all, { most: 3 })} can connect AIs to ${has.user.name}, and see whatever it sees.` : `Nobody can connect an AI to ${has.user.name} yet.`}
      {fresh.length > 0 &&  <Strong>{listed(fresh, { most: 3 })} cannot open {called(node)} without it.</Strong>}
    </Strip>
  );
}

/** The command that does the same. */
function Command({ node, user, share }: { node: Entry; user: string; share: Share }) {
  return <Text quiet small><Code>{`nbk share ${quoted(targetOf(node))} ${user} --as ${share.level}${share.only_here ? ' --only-this-folder' : ''}${share.until ? ` --until ${new Date(share.until).toISOString().slice(0, 10)}` : ''}`}</Code></Text>;
}

/** Only this folder, and until. */
function Extras({ node, share, onChange }: { node: Entry; share: Share; onChange: (share: Share) => void }) {
  return (
    <>
      {node.holds_nodes && node.kind !== 'user' && <Section><Switch name="Only this folder" note="Folders inside it stay closed" on={share.only_here} onSwitch={(only_here) => onChange({ ...share, only_here })} /></Section>}
      <Section title="Ends"><Until value={share.until} onPick={(until) => onChange({ ...share, until })} /></Section>
    </>
  );
}
function Until({ value, onPick }: { value: number | null; onPick: (at: number | null) => void }) {
  const { midnight } = useWords();
  const { since } = useGoing();
  // The last moment the server spoke is now, also in a picture.
  const today = midnight(since || Date.now());
  return <PickTime label="Never" value={value} clears min={today + DAY} quick={[{ name: 'Tomorrow', at: today + DAY }, { name: 'In a week', at: today + 7 * DAY }, { name: 'In a month', at: today + 30 * DAY }]} onPick={onPick} />;
}

/** What one person has, and changing it. Every change counts at once. */
function Card({ node, has, me, admins, open, onGive }: { node: Entry; has: Has; me: string; admins: number; open: ReadonlySet<string>; onGive: (share: Share | null) => void }) {
  if (has.owner) return <Text quiet>Their own folder is always theirs.</Text>;
  const from = has.above;
  const share: Share = has.here ?? { level: has.level, only_here: false, until: null };
  const last = has.level === 'admin' && admins === 1;
  const not = (level: Level) => (last && level !== 'admin' ? 'Nobody else is Admin here' : from && RANK[level] < RANK[from.share.level] ? `Has ${LEVEL[from.share.level]} from ${from.from?.name ?? 'above'}` : undefined);
  return (
    <>
      <Connects has={has} node={node} open={open} />
      <OneOf label={`What ${has.user.name} can do`} careful options={levelsFor(node, not)} value={has.level} onPick={(level) => onGive(from && level === from.share.level ? null : { ...share, level })} />
      {has.here && <Extras node={node} share={share} onChange={onGive} />}
      {!has.here && from && <Text quiet>This comes from {from.from?.name ?? 'a folder above'}. {has.user.name} can be given more here, and not less.</Text>}
      {has.here && (
        <>
          <Command node={node} user={has.user.id} share={share} />
          <ActRow><Go quiet to={`/node/${has.user.id}`}>{has.user.avatar ? `See what ${has.user.name} can reach` : `Open ${has.user.name}'s page`}</Go><Act do={{ label: from ? `Back to ${LEVEL[from.share.level]} from ${from.from?.name ?? 'above'}` : has.user.id === me ? 'Leave' : 'Remove', not: () => (last ? 'Nobody else is Admin here' : undefined), does: () => onGive(null) }} /></ActRow>
        </>
      )}
    </>
  );
}

/** Someone new. Nothing is shared until the button is pressed. */
function Adding({ node, user, start, open, onCancel, onShare }: {
  node: Entry;
  user: Pick<User, 'id' | 'name' | 'avatar'>;
  start: Level;
  open: ReadonlySet<string>;
  onCancel: () => void;
  onShare: (share: Share) => void;
}) {
  const [share, setShare] = useState<Share>({ level: start, only_here: false, until: null });
  // Who can connect an AI to an avatar is on the avatar's own list.
  const { data } = useAsk('get_access', user.avatar ? { ref: `node:${user.id}` } : null);
  const has = { user, connects: data?.users.filter((one) => one.level === 'admin').map((one) => one.user) };
  return (
    <>
      <Heading lead={{ face: user.id }} name={user.name}>Cannot open {called(node)} yet</Heading>
      <Connects has={has} node={node} open={open} />
      <OneOf label={`What ${user.name} can do`} options={levelsFor(node)} value={share.level} onPick={(level) => setShare({ ...share, level })} />
      <Extras node={node} share={share} onChange={setShare} />
      <Command node={node} user={user.id} share={share} />
      <ActRow><Act do={{ label: 'Cancel', does: onCancel }} /><Act main do={{ label: 'Share', icon: UserRoundPlus, does: () => onShare(share) }} /></ActRow>
    </>
  );
}

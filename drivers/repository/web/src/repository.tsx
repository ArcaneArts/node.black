// The page of a repository: its files, its history and its branches. One screen
// for all of it, so what is around a file stays while somebody looks around.

import { AddSshKey, type KindScreen, NodeScreen, replace, toRef, useLinks } from '@node-black/app';
import { type Entry, hasPath, type Part, pathOf as treePath, refInto, useAsk, useNode } from '@node-black/client';
import { Act, ActRow, type Acts, Copy, Dialog, Loading, Nothing, Section, show, Tabs, Text } from '@node-black/ui';
import { KeyRound, Link2, Terminal } from 'lucide-react';
import { useEffect, useMemo } from 'react';
import { Branches } from './branches.tsx';
import { CommitPage } from './commit.tsx';
import { type Branch, type Place, pathOf, placeOf, useBranches } from './data.ts';
import { useFile } from './file.tsx';
import { Files } from './files.tsx';
import { History } from './history.tsx';
import { usePlaces } from './places.ts';
import { PullPage } from './pull.tsx';
import { Pulls } from './pulls.tsx';
import { RunPage } from './run.tsx';
import { Runs } from './runs.tsx';
import { Seek } from './seek.tsx';

/** In the Code app the way back is its list. */
export interface Around {
  title?: string;
  back?: { to: string; name: string };
}

export default function Repository({ node, at, title, back }: KindScreen & Around) {
  const places = usePlaces(node);
  const { branches, main, error } = useBranches(node.ref);
  const around: Around = { ...(title !== undefined && { title }), ...(back && { back }) };
  if (places.commit) return <CommitPage node={node} id={places.commit} />;
  if (at.kind === 'record' && at.type === 'pull') return <PullPage node={node} id={at.id} />;
  if (at.kind === 'record' && at.type === 'run') return <RunPage key={at.id} node={node} id={at.id} />;
  if (!branches) return <NodeScreen node={node} at={at} {...around}>{error ? <Nothing title="This repository cannot be read">{error.message}</Nothing> : <Loading />}</NodeScreen>;
  if (branches.length === 0) return <NodeScreen node={node} {...around}><Nothing title="Nothing in it yet" act={{ label: 'Show the address', icon: Terminal, does: () => show((close) => <Clone node={node} onClose={close} />) }}>Push to it, and the files show up here.</Nothing></NodeScreen>;
  const asked = at.kind === 'path' ? at.path : (places.at ?? main);
  const place = placeOf(asked, branches);
  if (!place) return <NodeScreen node={node} {...around}><Nothing title={`There is no branch called ${asked}`} act={{ label: 'Show the branches', does: () => places.open({ name: main, path: '' }, 'branches') }}>It may have been merged and removed.</Nothing></NodeScreen>;
  return <Version node={node} at={at} place={place} branches={branches} main={main} around={around} />;
}

/** One place in one version of it. */
function Version({ node, at, place, branches, main, around }: { node: Entry; at: Part; place: Place; branches: readonly Branch[]; main: string; around: Around }) {
  const places = usePlaces(node);
  const top = place.path === '';
  const { data: here, error } = useNode(top ? null : refInto(node.ref, pathOf(place)));
  const acts = useActs(node, place, branches);
  const { data: waiting } = useAsk('tally', { ref: node.ref, query: { kind: 'pull', only: [{ field: 'state', is: 'equal', value: 'open' }] } });
  // Somebody went up to the name of a branch in the path.
  const away = top && at.kind === 'path';
  useEffect(() => { if (away) replace(places.to(place, places.side)); }, [away, places, place.name]);
  const isFile = here !== undefined && here.kind !== 'folder';
  const file = useFile(node, place, isFile && places.side === 'files' ? here : null, acts, branches);
  const { body, ...frame } = file ?? { acts, body: null };
  const tabs = (
    <Tabs
      label="Parts of the repository" at={places.side} onGo={(side) => places.open(side === 'branches' || side === 'pulls' || side === 'runs' ? { name: place.name, path: '' } : place, side)}
      tabs={[{ id: 'files', name: isFile ? 'File' : 'Files' }, { id: 'pulls', name: 'Pull requests', count: waiting?.[0]?.count ?? 0 }, { id: 'runs', name: 'Runs' }, { id: 'history', name: 'History' }, { id: 'branches', name: 'Branches', count: branches.length }, { id: 'search', name: 'Search' }]}
    />
  );
  const part = places.side === 'history' ? <History key={pathOf(place)} node={node} place={place} />
    : places.side === 'search' ? <Seek key={place.name} node={node} place={place} />
    : places.side === 'pulls' ? <Pulls node={node} branches={branches} main={main} />
    : places.side === 'runs' ? <Runs node={node} branches={branches} main={main} />
    : places.side === 'branches' ? <Branches node={node} main={main} branches={branches} />
    : error ? <Nothing title={`There is no ${place.path} here`} act={{ label: 'Go to the top', does: () => places.open({ name: place.name, path: '' }) }}>It may be on another branch, or it was moved.</Nothing>
    : !top && !here ? <Loading />
    : <Files key={pathOf(place)} node={node} place={place} branches={branches} main={main} />;
  return <NodeScreen node={node} at={at} {...frame} {...(top && around)}>{body ?? <>{tabs}{part}</>}</NodeScreen>;
}

/** What can be done with a place in a repository. */
export function useActs(node: Entry, place: Place, branches: readonly Branch[]): Acts<Entry> {
  const links = useLinks();
  return useMemo(() => {
    const now = place.fixed ? place.name : branches.find((one) => one.name === place.name)?.commit.id;
    return [
      { id: 'repository.clone', label: 'Clone', icon: Terminal, does: () => show((close) => <Clone node={node} onClose={close} />) },
      {
        id: 'repository.permalink', label: 'Copy link to this version', icon: Link2, fits: () => now !== undefined,
        does: () => links.copy(place.path ? toRef(refInto(node.ref, `${now}/${place.path}`)) : `${toRef(node.ref)}?at=${now}`, 'Link copied. It shows this version, whatever changes later.'),
      },
    ];
  }, [node, place.name, place.path, branches, links]);
}

function Clone({ node, onClose }: { node: Entry; onClose: () => void }) {
  const links = useLinks();
  // By its path, which people can read. Somebody who cannot see the way to it
  // has its ID, which also survives a rename.
  const path = hasPath(node) ? treePath(node).split('/').map(encodeURIComponent).join('/') : `/${node.ref}`;
  const { data: me } = useAsk('me', {});
  const http = links.to(`/git${path}.git`);
  const into = /^[\w.-]+$/.test(node.name) ? node.name : `'${node.name.replaceAll("'", "'\\''")}'`;
  const over = <><Copy text={`git clone ${http} ${into}`} /><Text quiet>Git asks for a name and a password. The name is yours. The password is a key, and not what you sign in with. You make one on your own page, below “Connect an AI”, with “A key for a script”.</Text></>;
  if (!me?.ssh) return <Dialog title={`Clone ${node.name}`} onClose={onClose}>{over}</Dialog>;
  return (
    <Dialog title={`Clone ${node.name}`} onClose={onClose}>
      <Section title="With an SSH key">
        {/* A quote is fine in an address, and not in a shell. */}
        <Copy text={`git clone ssh://git@${new URL(http).hostname}:${me.ssh.port}${path.replaceAll("'", '%27')}.git ${into}`} />
        <Text quiet>The first time, it shows the key of the server and asks whether you know it. Say yes only if it is this one:</Text>
        <Copy text={me.ssh.fingerprint} />
        <ActRow><Act do={{ label: 'Add an SSH key', icon: KeyRound, does: () => { show((close) => <AddSshKey onClose={close} />); } }} /></ActRow>
      </Section>
      <Section title="With a name and a password">{over}</Section>
    </Dialog>
  );
}

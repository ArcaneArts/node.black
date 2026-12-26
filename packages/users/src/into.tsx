// The two ways in to an avatar: a person signs in to it, and an AI connects to it
// over MCP. It has at most one of each. Taking one off ends it, or moves it to
// another avatar.

import { useSetup } from '@node-black/app';
import { useAsk, useClient, useList, type WayKind } from '@node-black/client';
import { Act, ActRow, type Acts, Dialog, List, PickPerson, type Row, say, Section, show, Strip, Text, useWords } from '@node-black/ui';
import { ArrowRight, Link2, Plug, Unplug, UserRound, UserRoundPlus } from 'lucide-react';
import { useState } from 'react';
import { type AccountPage, looksAfter } from './account.ts';
import { Invite, LetPersonIn, useMayInvite } from './invite.tsx';

const OFFLINE = 'Needs a connection';

export function WaysInto({ page, onConnect }: { page: AccountPage; onConnect: () => void }) {
  const { user, self, free, keeps, mcp, me, online, now } = page;
  const { ago } = useWords();
  const mayInvite = useMayInvite();
  if (!user) return null;
  const not = () => (online ? undefined : OFFLINE);
  const used = mcp && (mcp.used === null ? 'not used yet' : now - mcp.used < 120_000 ? 'in use now' : `used ${ago(mcp.used)}`);
  const rows: Row[] = [
    { id: 'person', name: 'A person', icon: UserRound, dim: free, note: self ? 'You sign in here' : free ? 'Nobody signs in' : `Signs in as ${user.handle}` },
    { id: 'mcp', name: 'An AI, over MCP', icon: Plug, dim: !mcp, note: mcp ? `${mcp.name}, ${used}` : 'Nothing is connected' },
  ];
  const has = (on: Row) => (on.id === 'mcp' ? mcp !== undefined : self);
  const open = (way: string, moves: boolean) => { show((close) => <TakeOff page={page} way={way === 'mcp' ? 'mcp' : 'person'} moves={moves} onClose={close} />); };
  const acts: Acts<Row> = [
    { id: 'into.connect', label: mcp ? 'Connect another AI' : 'Connect an AI', icon: Plug, fits: (on) => on.id === 'mcp' && keeps, not, does: onConnect },
    // Somebody who lost everything needs a new link, and that takes an Admin of everything.
    { id: 'into.invite', label: free ? 'Let a person in' : 'Make a new link', icon: Link2, fits: (on) => on.id === 'person' && !self && (free ? keeps || page.manages : me?.level === 'admin'), not: () => not() ?? mayInvite, does: () => { show((close) => <LetPersonIn user={user} onClose={close} />); } },
    { id: 'into.move', label: 'Move to another avatar', icon: ArrowRight, fits: (on) => keeps && has(on), not, does: (on) => open(on.id, true) },
    { id: 'into.off', label: 'Take off', icon: Unplug, fits: (on) => keeps && has(on), not, does: (on) => open(on.id, false) },
  ];
  return <Section title="Ways in"><List label="Ways in" rows={rows} acts={acts} /></Section>;
}

/** Says what will happen before it does. Neither can be taken back by undo. */
function TakeOff({ page: { user, users, me, mcp }, way, moves, onClose }: { page: AccountPage; way: WayKind; moves: boolean; onClose: () => void }) {
  const client = useClient();
  const { signedOut } = useSetup();
  const { items: all } = useList('avatars', {});
  // Their key stays behind, and nobody else has it.
  const { data: vaults } = useAsk('find', way === 'person' ? { kind: 'vault', limit: 1 } : null);
  const [[to], setTo] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  if (!user || !me) return null;
  const isPerson = way === 'person';
  const what = isPerson ? 'You' : (mcp?.name ?? 'The AI');
  const fits = all.filter((one) => one.id !== user.id && looksAfter(me.user.id, one) && !(isPerson ? one.person : one.mcp));
  const target = all.find((one) => one.id === to) ?? users.find((one) => one.id === to);
  const go = () => {
    setBusy(true);
    client.do('take_way_in', { user: user.id, way, ...(moves && { to }) }).done.then(() => {
      onClose();
      if (isPerson) return signedOut(target ? `You sign in to ${target.name} now.` : `Nobody signs in to ${user.name} any more.`);
      say(target ? `${what} is ${target.name} now` : `${what} is off ${user.name} for good`);
    }, () => setBusy(false));
  };
  const nobody = moves && fits.length === 0;
  return (
    <Dialog
      title={moves ? `Move ${isPerson ? 'how you sign in' : what}` : isPerson ? `Take yourself off ${user.name}` : `Take off ${what}`} stays onClose={onClose}
      foot={<><Act do={{ label: 'Cancel', does: onClose }} />{!nobody && <Act main busy={busy} do={{ label: moves ? 'Move it' : 'Take it off', not: () => (moves && !to ? 'Pick an avatar first' : undefined), does: go }} />}</>}
    >
      {nobody ? (
        <>
          <Text>{isPerson ? 'You look after no avatar that nobody signs in to.' : 'You have no other avatar without an AI.'} Make one first.</Text>
          <ActRow><Act do={{ label: 'Make an avatar', icon: UserRoundPlus, does: () => { show((close) => <Invite onClose={close} onMade={(made) => setTo([made.id])} />); } }} /></ActRow>
        </>
      ) : (
        <>
          {moves && <PickPerson label="Which avatar gets it" people={fits.map((one) => one.id)} value={to ? [to] : []} onPick={setTo} />}
          {isPerson ? (
            <>
              <Text>{moves
                ? `From then on you sign in to ${target?.name ?? 'that avatar'}, with the same passkeys, the same app and the same codes. ${user.name} stays, and you look after it.`
                : `Your passkeys, your authenticator app and your codes stop working. ${user.name} stays, with everything it has, and only an Admin can let somebody in again.`}</Text>
              <Strip tone="attention">Every browser and app that is signed in as {user.name} is signed out, this one as well. What you left running stops.</Strip>
              {vaults && vaults.items.length > 0 && <Strip tone="attention" title="Encrypted vaults do not come along.">Save the file of each one that only you can open, from its menu. Without it, nobody ever opens that one again.</Strip>}
            </>
          ) : (
            <Text>{moves
              ? `From then on it works as ${target?.name ?? 'that avatar'}, and can do what ${target?.name ?? 'that'} can. It can reach nothing through ${user.name} any more.`
              : `It can reach nothing here any more, and its key never works again. ${user.name} stays, with everything it has.`}</Text>
          )}
        </>
      )}
    </Dialog>
  );
}

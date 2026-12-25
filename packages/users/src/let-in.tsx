// A program sent somebody here to be let in: an AI that wants to use their
// account, or an app of ours that signs in as them. Anybody can make such a
// request and write any name into it. So this page says what is claimed and what
// is known, and no is as easy as yes.

import { proven, toPath, toRef, useMe, useRoute, useSetup, whyNot } from '@node-black/app';
import { type Asking, type Entry, Problem, refOf, useList, useNode } from '@node-black/client';
import { Act, ActRow, Facts, Front, Go, Loading, Strip, Text } from '@node-black/ui';
import { type ReactNode, useEffect, useState } from 'react';
import { useAccount } from './account.ts';
import { type Choice, Choose } from './connect.tsx';
import { insideOf } from './reach.ts';

interface Answers {
  /** Who asks and where the answer goes, for both kinds. */
  known: ReactNode;
  no: () => void;
  yes: (choice?: Choice) => Promise<void>;
}

export default function LetIn() {
  const { auth } = useSetup();
  const me = useMe();
  const id = useRoute().query.get('request') ?? '';
  const [asking, setAsking] = useState<Asking | Error | null>(null);
  const [done, setDone] = useState<'in' | 'out' | null>(null);
  useEffect(() => {
    let wanted = true;
    auth?.asking(id).then((it) => { if (wanted) setAsking(it); }, (e: Error) => { if (wanted) setAsking(e); });
    return () => { wanted = false; };
  }, [auth, id]);

  if (!auth || asking instanceof Error) {
    return (
      <Front title="Nothing was let in" note={asking instanceof Error ? `${whyNot(asking)}.` : 'Signing in happens somewhere else here.'}>
        <Text><Go to={toPath('/')}>Open node.black</Go></Text>
      </Front>
    );
  }
  if (!asking || !me) return <Front title="One moment"><Loading /></Front>;
  if (done) {
    return (
      <Front title={done === 'in' ? `${asking.app} is in` : `${asking.app} stays out`} note="You can close this page.">
        {done === 'in' && <Text>It is on the page of <Go to={toRef(refOf(me.user.id))}>your account</Go>. You can cut it off there.</Text>}
      </Front>
    );
  }
  /** Out of this app, to where the program waits. If that is another app, this
   * page stays, so it says how it ended. */
  const leave = (how: 'in' | 'out', { go }: { go: string }) => {
    setDone(how);
    location.assign(go);
  };
  const answers: Answers = {
    known: (
      <>
        <Facts
          facts={[
            { name: 'It says it is', value: asking.app },
            { name: 'The answer goes to', value: asking.goes_to ?? 'A program on this device' },
            { name: 'You are', value: me.user.name },
          ]}
        />
        <Strip tone="attention">Only go on if you started this yourself, just now.</Strip>
      </>
    ),
    no: () => { auth.turnAway(id).then((it) => leave('out', it), (e: Error) => setAsking(e)); },
    yes: async (choice) => {
      const it = await proven(auth, () => auth.letIn(id, choice && { name: choice.name, ...choice.limits }));
      if (it) leave('in', it);
    },
  };
  if (asking.kind === 'device') return <OurApp name={asking.app} me={me.user.name} {...answers} />;
  return <Ai asking={asking} me={me.user.id} {...answers} />;
}

/** An app of ours is the person, so there is nothing to choose. */
function OurApp({ name, me, known, no, yes }: Answers & { name: string; me: string }) {
  const [busy, setBusy] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const go = () => {
    setBusy(true);
    setWrong(null);
    yes().catch((e: unknown) => setWrong(whyNot(e))).finally(() => setBusy(false));
  };
  return (
    <Front title={`Let ${name} in?`} note={`It is signed in as you then, ${me}, and can do everything you can.`}>
      {known}
      {wrong && <Strip tone="trouble">{wrong}</Strip>}
      <ActRow><Act do={{ label: 'No', does: no }} /><Act main busy={busy} do={{ label: 'Let it in', does: go }} /></ActRow>
    </Front>
  );
}

/** An AI uses the account of the person, or it is an avatar. */
function Ai({ asking, me, ...answers }: Answers & { asking: Asking; me: string }) {
  const { items: users, loading } = useList('avatars', {});
  const avatar = users.find((one) => one.avatar && (one.handle === asking.avatar || one.id === asking.avatar));
  const { data: node, error } = useNode(asking.avatar === null ? refOf(me) : avatar ? refOf(avatar.id) : null);
  if (asking.avatar !== null && !loading && !avatar) {
    return <Refused asking={asking} no={answers.no}>There is no avatar called {asking.avatar} here.</Refused>;
  }
  if (error || (avatar && node && node.level !== 'admin')) {
    return <Refused asking={asking} no={answers.no}>Only somebody who is Admin of {avatar?.name ?? 'this account'} can let an AI in as {avatar?.name ?? 'it'}.</Refused>;
  }
  if (!node) return <Front title={`Let ${asking.app} in?`} wide><Loading /></Front>;
  return <Limits asking={asking} node={node} {...answers} />;
}

function Refused({ asking, no, children }: { asking: Asking; no: () => void; children: ReactNode }) {
  return <Front title={`${asking.app} cannot come in`} note={children}><ActRow><Act main do={{ label: 'Tell it so', does: no }} /></ActRow></Front>;
}

function Limits({ asking, node, known, no, yes }: Answers & { asking: Asking; node: Entry }) {
  const { user, map, own, said, who } = useAccount(node);
  const as = user?.avatar ? user : undefined;
  return (
    <Front
      wide title={as ? `Let ${asking.app} in as ${as.name}?` : `Let ${asking.app} in?`}
      note={as ? `It becomes ${as.name}, and can use everything that is shared with ${as.name}.` : 'It uses your account, as far as you allow it here. You can change that later, and cut it off at any time.'}
    >
      {known}
      {!user || !map ? <Loading /> : (
        <Choose
          account={{ user, map, own: (id) => own(id).level, said, holds: insideOf(map, who) }} start={{ name: asking.app, level: 'read', only: [] }} does="Let it in" no="No" onCancel={no}
          onSave={async (choice) => {
            try {
              await yes({ ...choice, limits: choice.limits ?? { level: 'write', only: null } });
              return undefined;
            } catch (e) {
              if (e instanceof Problem) return { name: e.message };
              throw e;
            }
          }}
        />
      )}
    </Front>
  );
}

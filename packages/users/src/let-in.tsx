// A program sent somebody here to be let in: an AI that becomes one of their
// avatars, or an app of ours that signs in as them. Anybody can make such a
// request and write any name into it. So this page says what is claimed and what
// is known, and no is as easy as yes.

import { proven, toPath, toRef, useMe, useRoute, useSetup, whyNot } from '@node-black/app';
import { type Asking, Problem, refOf, useList } from '@node-black/client';
import { Act, ActRow, Facts, Form, Front, Go, Loading, show, Strip, Text } from '@node-black/ui';
import { UserRoundPlus } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { looksAfter } from './account.ts';
import { Invite } from './invite.tsx';

/** What an AI becomes. */
interface Choice {
  avatar: string;
  name: string;
}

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
  const [as, setAs] = useState('');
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
        {done === 'in' && <Text>You find it on <Go to={toRef(refOf(as))}>the page of the avatar</Go>, and can cut it off there.</Text>}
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
      const it = await proven(auth, () => auth.letIn(id, choice));
      if (!it) return;
      setAs(choice?.avatar ?? me.user.id);
      leave('in', it);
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

/** An AI becomes one avatar, and can do what that can. Which one is for the person to
 * say, and not for the program. */
function Ai({ asking, me, known, no, yes }: Answers & { asking: Asking; me: string }) {
  const { items: users, loading } = useList('avatars', {});
  const [picked, setPicked] = useState<string | null>(null);
  // Themselves last: that gives away the most.
  const mine = users.filter((one) => looksAfter(me, one)).toSorted((a, b) => Number(a.id === me) - Number(b.id === me));
  const user = mine.find((one) => one.id === picked);
  const options = Object.fromEntries(mine.map((one) => [one.id, { name: one.id === me ? `${one.name}, which is you` : one.name, note: one.id === me ? 'Everything you can do' : one.mcp ? 'What is shared with it. Has an AI already' : 'What is shared with it' }]));
  return (
    <Front wide title={`Let ${asking.app} in?`} note="It becomes one of your avatars, and can do what that avatar can.">
      {known}
      {loading ? <Loading /> : (
        <Form
          key={mine.length}
          fields={[
            { id: 'avatar', name: 'Which avatar does it become?', holds: { one_of: mine.map((one) => one.id) }, options, required: true },
            { id: 'name', name: 'Name of the connection', holds: 'text', required: true, help: 'To recognize it by on the page of the avatar.' },
          ]}
          start={{ avatar: picked, name: asking.app }} does="Let it in" no="No" onCancel={no} onChange={(now) => setPicked(typeof now.avatar === 'string' ? now.avatar : null)}
          onSave={async (now) => {
            try {
              await yes({ avatar: String(now.avatar), name: String(now.name ?? '').trim() });
              return undefined;
            } catch (e) {
              if (e instanceof Problem) return { name: e.message };
              throw e;
            }
          }}
        >
          <ActRow><Act do={{ label: 'Make a new avatar for it', icon: UserRoundPlus, does: () => { show((close) => <Invite onClose={close} onMade={(made) => setPicked(made.id)} />); } }} /></ActRow>
          {user?.id === me && <Strip tone="attention">History shows what it does as yours. For an AI that should have less, make an avatar.</Strip>}
          {user?.mcp && <Strip tone="attention" title={`Something is connected to ${user.name} now.`}>An avatar has one AI at a time, so it stops when this one comes in.</Strip>}
        </Form>
      )}
    </Front>
  );
}

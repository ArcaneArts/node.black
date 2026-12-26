// The pages before the app: signing in, accepting an invitation, and the very
// first start. Nobody ever types a password.

import { type AboutServer, Problem, type User } from '@node-black/client';
import { Act, Codes, type Field, Form, Front, Loading, Strip, Text, type Values } from '@node-black/ui';
import { ArrowLeft, ExternalLink, Fingerprint, KeyRound, Server, Smartphone, StickyNote } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { AddApp, DIGITS, nextDigits } from './app-code.tsx';
import { type Auth, whyNot } from './auth.ts';
import { AskBeside } from './beside.tsx';

/** A button for a passkey, with what went wrong under it. */
function WithPasskey({ label, run, main = false }: { label: string; run: () => Promise<void>; main?: boolean }) {
  const [wrong, setWrong] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  return (
    <>
      <Act busy={busy} main={main} do={{ label, icon: Fingerprint, does: () => { setBusy(true); setWrong(null); run().catch((e: unknown) => setWrong(whyNot(e))).finally(() => setBusy(false)); } }} />
      {wrong && <Strip>{wrong}</Strip>}
    </>
  );
}

const KEPT: Field = { id: 'code', name: 'Code', holds: 'text', required: true, example: 'K7QF-93MD-XWPT-2HVA' };

/** Does something with what was typed, and says under the field what was wrong. */
const under = (field: string, does: (values: Values) => Promise<void>) => async (values: Values) => {
  try {
    await does(values);
  } catch (e) {
    if (e instanceof Problem) return { [field]: e.message };
    throw e;
  }
  return undefined;
};

type How = 'pick' | 'app' | 'beside' | 'code';

/** `inApp` is where the same page is in our main app. The camera of a phone opens a
 * browser, and somebody may be signed in in the app only. */
export function SignIn({ auth, about, onIn, why, inApp }: { auth: Auth; about: AboutServer; onIn: () => void; why?: string | undefined; inApp?: string | undefined }) {
  const passkeys = auth.passkeysWork();
  // Without passkeys the app is the first thing somebody has at hand.
  const first: How = about.demo ? 'code' : passkeys || auth.outside ? 'pick' : 'app';
  const [how, setHow] = useState<How>(first);
  const [again, setAgain] = useState(false);
  const other = (to: How, label: string, icon: typeof KeyRound) => (how === to ? null : <Act plain={how !== 'pick'} do={{ label, icon, does: () => setHow(to) }} />);
  const others = (
    <>
      {how !== 'pick' && passkeys && <WithPasskey label="Use a passkey" run={async () => { await auth.passkey(); onIn(); }} />}
      {other('app', 'Use an authenticator app', KeyRound)}
      {other('beside', auth.outside ? 'Use the browser or a phone' : 'Use a phone that is signed in', Smartphone)}
      {other('code', about.demo ? 'Use a code from the terminal' : 'Use a code I kept', StickyNote)}
      {inApp && <Act plain do={{ label: 'I am signed in in the app', icon: ExternalLink, does: () => { location.href = inApp; } }} />}
      {auth.elsewhere && <Act plain do={{ label: 'Use another address', icon: Server, does: auth.elsewhere }} />}
    </>
  );
  const titled = (title: string, note: ReactNode, children: ReactNode) => <Front title={title} note={why ?? note}>{children}{others}</Front>;
  switch (how) {
    case 'pick':
      return (
        <Front title="Sign in" {...(why && { note: why })}>
          {passkeys && <WithPasskey main label="Use a passkey" run={async () => { await auth.passkey(); onIn(); }} />}
          {others}
          <Text quiet small>No way in? An Admin can send you a new invitation.</Text>
        </Front>
      );
    case 'app':
      return titled('Sign in', 'With the code from your authenticator app.', (
        <Form
         
          fields={[{ id: 'user', name: 'Name', holds: 'text', required: true, fills: 'username', help: 'The short one, such as sam' }, DIGITS, ...nextDigits(again)]}
          does="Sign in"
          onSave={async ({ user, digits, next }) => {
            try {
              await auth.authenticator(String(user).trim(), String(digits), next ? String(next) : undefined);
            } catch (e) {
              if (!(e instanceof Problem)) throw e;
              // Typed letters stay, because only the fields change.
              if (!again && e.wrong.error === 'refused') setAgain(true);
              return { digits: e.message };
            }
            onIn();
            return undefined;
          }}
        />
      ));
    case 'beside':
      return titled('Sign in from another device', undefined, <AskBeside auth={auth} onYes={onIn} />);
    case 'code':
      return titled(
        about.demo ? 'Who do you want to be?' : 'Use a code you kept',
        about.demo ? 'Everybody in this demo is made up. The terminal shows a link and a code for each of them.' : 'You got ten of them when you came in for the first time. Each works once.',
        <Form fields={[about.demo ? { ...KEPT, example: 'dana-k7qf93' } : KEPT]} does="Sign in" onSave={under('code', async ({ code }) => { await auth.code(String(code)); onIn(); })} />,
      );
  }
}

/** Nobody has come yet. The code says that whoever is here is the one who started
 * the server. */
export function First({ onCode }: { onCode: (code: string) => void }) {
  return (
    <Front title="Set up node.black" note="Nobody has signed in here yet. The terminal where it was started shows a code. Whoever has it makes the organization.">
      <Form fields={[{ ...KEPT, name: 'Code from the terminal' }]} does="Continue" onSave={({ code }) => onCode(String(code).trim())} />
    </Front>
  );
}

/** A link with a code in it. In a demo that is all it takes. Anywhere else somebody
 * presses a button first, so that no link signs them in as somebody else. */
export function ComeIn({ auth, about, code, onIn }: { auth: Auth; about: AboutServer; code: string; onIn: () => void }) {
  const [wrong, setWrong] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const began = useRef(false);
  const go = () => {
    setBusy(true);
    auth.code(code).then(onIn, (e: unknown) => { setWrong(whyNot(e)); setBusy(false); });
  };
  useEffect(() => {
    if (!about.demo || began.current) return;
    began.current = true;
    go();
  });
  if (wrong) return <Front title="This link does not work" note={`${wrong}.`} />;
  if (about.demo) return <Front title="One moment"><Loading /></Front>;
  return <Front title="Sign in with this code?" note="It works once. Only go on if it is one of yours."><Act main busy={busy} do={{ label: 'Sign in', does: go }} /></Front>;
}

/** The codes for a bad day, right after somebody came for the first time. */
function Keep({ codes, handle, place, onDone }: { codes: readonly string[]; handle: string; place: string; onDone: () => void }) {
  return (
    <Front title="Keep these codes" note="Each lets you in once, if you ever lose your devices. Nobody can show them to you again, but you can make new ones.">
      <Codes codes={codes} file={`node.black codes of ${handle}.txt`} about={`Codes of ${handle} for ${place}. Each works once.`} />
      <Act main do={{ label: 'I have them', does: onDone }} />
    </Front>
  );
}

/** `place` is the address of the server, for whoever finds the codes in a year. */
export function Accept({ auth, code, place, onIn, onBack }: { auth: Auth; code: string; place: string; onIn: () => void; onBack: () => void }) {
  const [user, setUser] = useState<User | null>(null);
  const [names, setNames] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const [codes, setCodes] = useState<readonly string[] | null>(null);
  const passkeys = auth.passkeysWork();
  const [app, setApp] = useState(!passkeys);
  useEffect(() => {
    auth.invitation(code).then(({ user: found, first }) => { setUser(found); setNames(first); }, (e: unknown) => setWrong(e instanceof Problem && e.wrong.error === 'not_found' ? 'It was used already, or it is too old.' : (whyNot(e) ?? 'It cannot be read.')));
  }, [auth, code]);
  if (wrong) {
    return (
      <Front title="This code does not work" note={`${wrong} Ask whoever gave it to you for a new one.`}>
        <Act do={{ label: 'Back', icon: ArrowLeft, does: onBack }} />
      </Front>
    );
  }
  if (!user) return <Front title="One moment"><Loading /></Front>;
  if (codes) return <Keep codes={codes} handle={user.handle} place={place} onDone={onIn} />;
  if (names) {
    return (
      <Front title="Make your organization" note="Everything you keep here is in it. You can invite others later.">
        <Form
          fields={[
            { id: 'organization', name: 'What is it called?', holds: 'text', required: true, example: 'Tidewater' },
            { id: 'name', name: 'What are you called?', holds: 'text', required: true, example: 'Dana Vogel' },
          ]}
          start={{ name: user.name === 'Admin' ? '' : user.name }} does="Continue"
          onSave={async ({ organization, name }) => {
            try {
              setUser((await auth.begin(code, String(organization), String(name))).user);
              setNames(false);
            } catch (e) {
              if (e instanceof Problem && e.wrong.error === 'bad_input') return { [e.wrong.field]: e.message };
              throw e;
            }
            return undefined;
          }}
        />
      </Front>
    );
  }
  if (app) {
    return (
      <Front title={`Welcome, ${user.name}`} note={`Set up how you sign in. Your name for that is ${user.handle}.`}>
        <AddApp auth={auth} code={code} onAdded={setCodes} {...(passkeys && { onCancel: () => setApp(false) })} />
        {!passkeys && <Text quiet small>Passkeys need an address with https. You can add one later, if this server gets one.</Text>}
      </Front>
    );
  }
  return (
    <Front title={`Welcome, ${user.name}`} note="A passkey is the easiest way in: your fingerprint, your face, or the code of this device. Nobody can guess or steal it.">
      <WithPasskey main label="Make a passkey" run={async () => setCodes((await auth.acceptWithPasskey(code)).codes ?? [])} />
      <Act do={{ label: 'Use an authenticator app instead', icon: KeyRound, does: () => setApp(true) }} />
    </Front>
  );
}

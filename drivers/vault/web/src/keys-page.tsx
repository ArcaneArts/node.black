// What stands in place of an encrypted vault that somebody cannot open yet, and
// what is asked of those who can: letting somebody in, giving a key to another
// device, and saving a file.

import { useAsk } from '@node-black/client';
import { Act, ActRow, Code, Dialog, type Field, Form, Nothing, say, show, Strip, Strong, Text, useClock, usePerson, useWords } from '@node-black/ui';
import { FileKey, Fingerprint, KeyRound, Laptop, UserRound } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { saveFile } from './moving.tsx';
import { MyKey, type Wish } from './my-key.ts';
import type { Knocks, Sealed } from './sealed.ts';
import { isLeft, type Session, type State, whyNot } from './session.ts';

const trouble = (e: unknown): void => { if (!isLeft(e)) say(whyNot(e)); };

/** `Safari on a Mac`, for somebody who looks at another device. */
function thisDevice(): string {
  const { userAgent } = navigator;
  const browser = /Edg\//.test(userAgent) ? 'Edge' : /Firefox\//.test(userAgent) ? 'Firefox' : /Chrome\//.test(userAgent) ? 'Chrome' : /Safari\//.test(userAgent) ? 'Safari' : 'A browser';
  const where = /iPhone/.test(userAgent) ? 'an iPhone' : /iPad/.test(userAgent) ? 'an iPad' : /Android/.test(userAgent) ? 'Android' : /Mac/.test(userAgent) ? 'a Mac' : /Windows/.test(userAgent) ? 'Windows' : /Linux/.test(userAgent) ? 'Linux' : 'a device';
  return `${browser} on ${where}`;
}

/** This browser has no key of theirs. */
export function NoKey({ session, hasFile, name }: { session: Session; hasFile: boolean; name: string }) {
  const another = { label: 'Get it from another device', icon: Laptop, does: () => { show((close) => <FromAnother session={session} onClose={close} />); } };
  const passkey = { label: 'Use a passkey', icon: Fingerprint, does: () => { session.withPasskey().then((why) => { if (why) say(why); }, trouble); } };
  const others = [
    ...(session.asksPasskeys ? [another] : []),
    ...(hasFile ? [{ label: 'Open it with its file', icon: FileKey, does: () => askFile(session) }] : []),
    { label: 'I lost all of them', does: () => { show((close) => <Again session={session} onClose={close} />); } },
  ];
  return (
    <Nothing icon={KeyRound} title="Your key is not in this browser" act={session.asksPasskeys ? passkey : another} others={others}>
      {name} is encrypted, and only opens with your key. It is on the devices where you opened an encrypted vault before{session.asksPasskeys && ', and a passkey can bring it along'}.
    </Nothing>
  );
}

function FromAnother({ session, onClose }: { session: Session; onClose: () => void }) {
  const [code, setCode] = useState<string>();
  const [why, setWhy] = useState('');
  useEffect(() => {
    const stop = new AbortController();
    session.key.ask(thisDevice(), stop.signal).then(async (it) => {
      setCode(it.code);
      await it.key;
      if (stop.signal.aborted) return;
      onClose();
      say('Your key is in this browser now');
      await session.open(true);
    }).catch((e: unknown) => { if (!isLeft(e)) setWhy(whyNot(e)); });
    return () => stop.abort();
  }, [session]);
  return (
    <Dialog title="From another device" onClose={onClose}>
      <Text>Open an encrypted vault on a device where that works. It says that this one asks for your key, and shows a code. It has to be this one:</Text>
      {code && <Text><Strong><Code>{code}</Code></Strong></Text>}
      {why ? <Strip tone="trouble">{why}</Strip> : <Text quiet small>Leave this open until then.</Text>}
    </Dialog>
  );
}

function Again({ session, onClose }: { session: Session; onClose: () => void }) {
  return (
    <Dialog title="Begin again with a new key" onClose={onClose}>
      <Form fields={[]} does="Make a new key" onCancel={onClose} onSave={async () => {
        try { await session.beginAgain(); } catch (e) { return { '': whyNot(e) }; }
        onClose();
        return undefined;
      }}>
        <Text>Everybody who can open one of your encrypted vaults has to let you in again. A vault that only you could open, and that has no file, stays closed for good.</Text>
      </Form>
    </Dialog>
  );
}

const FILE: Field[] = [{ id: 'file', name: 'The file that opens it', holds: 'blob', required: true }];
function askFile(session: Session): void {
  show((close) => (
    <Dialog title="Open it with its file" onClose={close}>
      <Form fields={FILE} does="Open it" onCancel={close} onSave={async ({ file }) => {
        if (!(file instanceof File) || file.size > 100_000) return { file: 'This is not such a file' };
        try { await session.withFile(await file.text()); } catch (e) { return isLeft(e) ? undefined : { file: whyNot(e) }; }
        close();
        return undefined;
      }} />
    </Dialog>
  ));
}

/** They have a key, and nobody has let them in yet. */
export function Waiting({ session, state: { code, hasFile }, name }: { session: Session; state: State & { at: 'waiting' }; name: string }) {
  return (
    <Nothing icon={UserRound} title="Somebody has to let you in" act={{ label: 'Look again', does: () => void session.look() }} others={hasFile ? [{ label: 'Open it with its file', icon: FileKey, does: () => askFile(session) }] : []}>
      {name} is encrypted, so having access is not enough. Whoever can open it and has Write sees that you wait, with the code {code}.
    </Nothing>
  );
}

// For those who can open it.

/** Somebody waits, or another device of theirs does. The first of them. */
export function Asks({ session, sealed, can }: { session: Session; sealed: Sealed; can: boolean }) {
  const [knocks, setKnocks] = useState<readonly Knocks[]>([]);
  useEffect(() => {
    let over = false;
    if (can) sealed.knocking().then((all) => { if (!over) setKnocks(all); }, () => {});
    return () => { over = true; };
  }, [sealed, can]);
  const { now } = useClock();
  const { data } = useAsk('get_choices', {});
  const wishes = useMemo(() => MyKey.wishes((data?.values ?? {}) as Record<string, unknown>, now()), [data, now]);
  const [wish] = wishes;
  const [knock] = knocks.filter((one) => one.user !== sealed.me);
  if (wish) return <Strip title={`${wish.name} asks for your key.`} act={{ label: 'Compare the codes', does: () => { show((close) => <Give session={session} sealed={sealed} wish={wish} onClose={close} />); } }} />;
  if (knock) return <LetIn session={session} knock={knock} more={knocks.length - 1} />;
  // Whoever clears this browser would lose it.
  const isAlone = data !== undefined && !Object.keys(data.values).some((name) => name.startsWith('vault/key/'));
  if (isAlone && session.asksPasskeys) return <Strip tone="quiet" title="Your key is only on your devices." act={{ label: 'Keep it with a passkey', does: () => { session.keepWithPasskey().then((why) => say(why ?? 'Your passkey brings the key along now'), trouble); } }} />;
  return null;
}

function Give({ session, sealed, wish, onClose }: { session: Session; sealed: Sealed; wish: Wish; onClose: () => void }) {
  const answer = (does: Promise<void>, said: string) => { does.then(() => { onClose(); say(said); }, trouble); };
  return (
    <Dialog title={`${wish.name} asks for your key`} onClose={onClose}>
      <Text>Give it only if that device is in front of you and shows this code:</Text>
      <Text><Strong><Code>{wish.code}</Code></Strong></Text>
      <ActRow>
        <Act main do={{ label: 'The codes are the same', does: () => answer(session.key.give(wish, sealed.identity), `${wish.name} has your key now`) }} />
        <Act do={{ label: 'That is not me', does: () => answer(session.key.refuse(wish), 'It gets nothing') }} />
      </ActRow>
    </Dialog>
  );
}

function LetIn({ session, knock, more }: { session: Session; knock: Knocks; more: number }) {
  const { name } = usePerson(knock.user);
  const open = () => {
    show((close) => (
      <Dialog title={`Let ${name} in`} onClose={close}>
        <Form fields={[]} does="Let them in" onCancel={close} onSave={async () => {
          try { await session.letIn(knock.user, knock.key); } catch (e) { return isLeft(e) ? undefined : { '': whyNot(e) }; }
          close();
          say(`${name} can open it now`);
          return undefined;
        }}>
          <Text>{name} has access already, and gets the key with this.{knock.again && ` It is another key than the one ${name} had, such as after losing a device.`}</Text>
          <Text>To be sure that it is really theirs, ask them for the code on their screen. It has to be <Strong><Code>{knock.code}</Code></Strong>.</Text>
        </Form>
      </Dialog>
    ));
  };
  return <Strip who={[knock.user]} title={`${name} waits to be let in.`} act={{ label: 'Let in', does: open }}>{more > 0 && `So ${more === 1 ? 'does one more' : `do ${more} more`}.`}</Strip>;
}

/** Offers the file, once when the vault is new and later from its menu. */
export function askToKeepFile(session: Session, name: string, day: string, isNew: boolean): void {
  show((close) => (
    <Dialog title="A file that opens it" onClose={close}>
      <Form fields={[]} does="Save the file" no={isNew ? 'Not now' : 'Cancel'} onCancel={close} onSave={async () => {
        try {
          const text = await session.makeFile(name, day);
          if (text) saveFile(`${name.replace(/[/\\:]/g, '-')} key.txt`, text);
        } catch (e) { return isLeft(e) ? undefined : { '': whyNot(e) }; }
        close();
        return undefined;
      }}>
        <Text>If everybody who can open {name} loses their devices and passkeys, it is lost, and nobody can bring it back. This file still opens it then.</Text>
        <Text quiet>Whoever has the file and can reach the vault can read it. A drawer or another safe is a good place. {isNew ? 'You can save one later as well.' : 'It takes the place of an older one.'}</Text>
      </Form>
    </Dialog>
  ));
}

export const useDay = (): string => { const { day } = useWords(); const { now } = useClock(); return day(now()); };

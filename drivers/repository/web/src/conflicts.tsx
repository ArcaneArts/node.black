// Two branches changed the same place, and somebody says what stays. Saving
// brings the other branch into the one of the pull request, so whoever approves
// it sees the result.

import { go } from '@node-black/app';
import { type Entry, Problem, refInto, refToRecord, useClient } from '@node-black/client';
import { TextEditor } from '@node-black/editor';
import { Act, ActRow, Canvas, copyText, count, Go, Loading, Nothing, OneOf, say, Section, Text } from '@node-black/ui';
import { ArrowLeft, Check, Copy, Eye, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { type Answering, useAnswers } from './answers.ts';
import './code.css';
import { answersFor, both, type Chosen, type Conflict, type Conflicts as Found, isDone, keysOf, nameKeyOf, type Place, pathIn, pathOfKey, placesOf, resultOf, saysOf, type Side, wholeKeyOf } from './conflict.ts';
import { endOf, type Pull, type PullState, usePages } from './data.ts';
import { usePlaces } from './places.ts';
import { isPicture } from './what.ts';

/** How many files are on screen at first. Each has editors of its own. */
const SOME = 10;
const HOW = { how: 'merge' };

export function Conflicts({ node, pull, state, may }: { node: Entry; pull: Pull; state: PullState; may: boolean }) {
  const client = useClient();
  const { toPull } = usePlaces(node);
  const answers = useAnswers(refToRecord(node.ref, 'pull', pull.id));
  const [saving, setSaving] = useState(false);
  const { parts, loading, error, onEnd } = usePages<Found>(node.ref, 'conflicts', { ...HOW, limit: SOME }, (part, had) => (part.more ? { ...HOW, skip: had * SOME, limit: SOME } : null), pull.id);
  const [first] = parts;
  if (error && !first) return <Nothing title="The conflicts cannot be shown">{error.message}</Nothing>;
  if (loading || !first) return <Loading />;
  if (!first.conflicts) {
    if (state.merges === 'conflicts' && state.how === 'rebase') return <Nothing title="This has to be done on a computer">{`${pull.into} only takes commits that are put on top of it, and here they conflict one after the other. Rebase ${pull.from} with Git, and push it.`}</Nothing>;
    return <Nothing title="Nothing is in conflict any more" act={{ label: 'Show the changes', does: () => go(toPull(pull.id, 'changes')) }} />;
  }
  const { picks, rest, setRest } = answers;
  const files = parts.flatMap((one) => one.conflicts?.files ?? []);
  // With a side for the rest, that is also for the files that are not shown yet.
  const left = rest ? 0 : first.total - files.filter((one) => isDone(one, picks, rest)).length;
  const more = parts.at(-1)?.more === true;
  // Somebody pushed, and the answers for some of the files are still on their
  // way.
  const mixed = parts.some((one) => one.head !== first.head || one.into !== first.into);
  // What somebody wrote for a place that is not there any more. It is theirs to
  // take along, not ours to throw away.
  const asked = new Set(files.flatMap(keysOf));
  const lost = more || mixed ? [] : [...picks].flatMap(([key, one]) => (typeof one === 'object' && !asked.has(key) ? [{ key, text: one.own }] : []));

  const save = async () => {
    setSaving(true);
    const solved = [{ files: files.flatMap((one) => answersFor(one, picks, rest)), ...(rest && { rest }) }];
    const it = client.do('call', { ref: node.ref, action: 'catch_up_pull', on: pull.id, input: { solved, seen: first.head, seen_into: first.into } }, { quiet: true });
    try {
      await it.done;
      answers.forget();
      go(toPull(pull.id, 'changes'));
      say(`${pull.from} has everything from ${pull.into}`, it.undo);
    } catch (e) {
      const meanwhile = e instanceof Problem && e.wrong.error === 'conflict';
      say(meanwhile ? 'Somebody pushed meanwhile. What you chose is still here. Look at it again, and save.' : e instanceof Error ? e.message : String(e));
    }
    setSaving(false);
  };
  const not = () => (!may ? 'Needs Write' : saving ? 'Saving' : mixed ? 'Looking at what was pushed' : left > 0 ? `${count(left, 'file')} to go` : undefined);
  return (
    <>
      <Text quiet>{`Say what stays wherever ${pull.into} and ${pull.from} both changed something. It is saved on ${pull.from}, and ${pull.into} stays as it is.`}</Text>
      {files.map((one) => <File key={one.paths.join('\n')} node={node} one={one} pull={pull} found={first} answers={answers} may={may} />)}
      {more && <Act do={{ label: `Show ${count(Math.min(first.total - files.length, SOME), 'more file')}`, does: onEnd }} />}
      {lost.length > 0 && <Lost lost={lost} answers={answers} />}
      {first.total > 1 && (
        <Section title="Wherever you chose nothing">
          <OneOf
            label="Wherever you chose nothing" value={rest ?? 'ask'} onPick={(to) => setRest(to === 'ask' ? null : to)}
            options={[{ id: 'ask', name: 'Ask me' }, { id: 'into', name: pull.into }, { id: 'from', name: pull.from }].map((option) => ({ ...option, ...(!may && { not: 'Needs Write' }) })) as { id: Side | 'ask'; name: string }[]}
          />
        </Section>
      )}
      <Text quiet small>{left === 0 ? 'Everything is chosen.' : `${first.total - left} of ${count(first.total, 'file')} done.`}</Text>
      <ActRow><Act main do={{ label: `Save on ${pull.from}`, icon: Check, not, does: () => { void save(); } }} /></ActRow>
    </>
  );
}

interface One { node: Entry; one: Conflict; pull: Pull; found: Found; answers: Answering; may: boolean }

function File(it: One) {
  const { one, pull, answers: { picks, rest, pick }, may } = it;
  const [whole, setWhole] = useState(false);
  const places = placesOf(one);
  const text = resultOf(one, picks, rest);
  const path = pathIn(one, picks, rest);
  const title = one.paths.find((each) => (one.theirs ?? one.ours)?.path.startsWith(`${each}~`)) ?? one.theirs?.path ?? one.ours?.path ?? one.paths[0] ?? '';
  const nameKey = nameKeyOf(one);
  if (wholeKeyOf(one)) return <Whole {...it} title={title} />;
  if (whole && text !== null) {
    return (
      <Section title={path ?? title} act={<Act plain do={{ label: 'Back to choosing', icon: ArrowLeft, does: () => setWhole(false) }} />}>
        <Canvas reason="A whole file as it will be, with its colors and the numbers of its lines" label={`${path ?? title}, as it will be`}>
          <div className="rp-whole"><TextEditor key={text} id={`whole ${title}`} file={text} show={{ kind: 'code', name: endOf(title) }} locked /></div>
        </Canvas>
      </Section>
    );
  }
  const see = { label: 'See the whole file', icon: Eye, not: () => (text === null ? 'Choose everywhere in it first' : undefined), does: () => setWhole(true) };
  return (
    <Section title={title} act={<Act plain do={see} />}>
      {nameKey && (
        <Section quiet title="Both gave it another name">
          <OneOf label={`The name of ${title}`} value={sideOf(picks.get(nameKey) ?? rest)} onPick={(to) => pick(nameKey, to)} options={[{ id: 'into' as const, name: one.ours?.path ?? '' }, { id: 'from' as const, name: one.theirs?.path ?? '' }].map((option) => ({ ...option, ...(!may && { not: 'Needs Write' }) }))} />
        </Section>
      )}
      {places.map((place, i) => (
        <Section key={place.key} quiet {...(places.length > 1 && { title: `Place ${i + 1} of ${places.length}` })}>
          <Spot name={endOf(title)} label={places.length > 1 ? `Place ${i + 1} in ${title}` : title} place={place} pull={pull} value={picks.get(place.key) ?? rest} onPick={(to) => pick(place.key, to)} may={may} />
        </Section>
      ))}
    </Section>
  );
}

const sideOf = (pick: Chosen | null): Side | null => (pick === 'into' || pick === 'from' ? pick : null);

/** One place in a text, in both versions. */
function Spot({ name, label, place, pull, value, onPick, may }: { name: string; label: string; place: Place; pull: Pull; value: Chosen | null; onPick: (to: Chosen) => void; may: boolean }) {
  const own = value !== null && typeof value === 'object';
  // What somebody wrote comes back if they look at another choice in between.
  const [mine, setMine] = useState<string | null>(own ? value.own : null);
  const choose = (to: Side | 'both' | 'own') => {
    if (to !== 'own') return onPick(to);
    onPick({ own: mine ?? (value === 'into' || value === 'from' ? place[value] : both(place.into, place.from)) });
  };
  const options = [{ id: 'into' as const, name: pull.into }, { id: 'from' as const, name: pull.from }, { id: 'both' as const, name: 'Both' }, { id: 'own' as const, name: 'My own' }];
  return (
    <>
      <Canvas reason="The same place in two branches, with the lines around it" label={label}>
        <div className="rp-sides">
          {(['into', 'from'] as const).map((side) => (
            <figure key={side} data-out={(value !== null && value !== 'both' && value !== side) || undefined}>
              <figcaption>{side === 'into' ? pull.into : pull.from}</figcaption>
              <pre tabIndex={0} aria-label={`${side === 'into' ? pull.into : pull.from}: ${label}`}>
                {place.before && <span>{place.before}</span>}
                {place[side] ? <b>{place[side]}</b> : <em>Nothing is here</em>}
                {place.after && <span>{place.after}</span>}
              </pre>
            </figure>
          ))}
        </div>
      </Canvas>
      <OneOf label={`What stays: ${label}`} value={own ? 'own' : value} onPick={choose} options={options.map((option) => ({ ...option, ...(!may && { not: 'Needs Write' }) }))} />
      {own && (
        <Canvas reason="A few lines of code, written right here" label={`Your own words: ${label}`}>
          <div className="rp-own"><TextEditor id={place.key} file={value.own} show={{ kind: 'code', name }} locked={!may} focus={may && mine === null} onChange={({ text }) => { setMine(text); onPick({ own: text }); }} /></div>
        </Canvas>
      )}
    </>
  );
}

/** A file without places to choose: a picture, a link, or one that is gone on
 * one side. */
function Whole({ node, one, pull, found, answers: { picks, rest, pick }, may, title }: One & { title: string }) {
  const client = useClient();
  const { to } = usePlaces(node);
  const key = wholeKeyOf(one) ?? '';
  const { why, options } = saysOf(one, pull.into, pull.from);
  // As it is in the branch, where Git put nothing behind its name.
  const sides = [{ version: one.ours, name: pull.into, commit: found.into }, { version: one.theirs, name: pull.from, commit: found.head }]
    .flatMap(({ version, name, commit }) => (version ? [{ kind: version.kind, name, commit, path: one.paths.find((path) => version.path.startsWith(`${path}~`)) ?? version.path }] : []));
  const files = sides.filter(({ kind }) => kind === 'file' || kind === 'program');
  const [only] = files;
  const value = picks.get(key) ?? rest;
  return (
    <Section title={title} act={files.length === 1 && only ? <Go quiet to={to(only)}>See the file</Go> : undefined}>
      <Text quiet>{why}</Text>
      {(files.length > 1 || (only && isPicture(title))) && (
        <Canvas reason="A picture or another file in two branches, beside each other" label={title}>
          <div className="rp-sides">
            {files.map(({ name, commit, path }) => (
              <figure key={name} data-out={(value !== null && (value === 'into') !== (name === pull.into)) || undefined}>
                <figcaption>{name}</figcaption>
                {isPicture(title) ? <img src={client.wire.address({ ref: refInto(node.ref, `${commit}/${path}`) })} alt={`${title} on ${name}`} /> : <Go quiet to={to({ name, path })}>See the file</Go>}
              </figure>
            ))}
          </div>
        </Canvas>
      )}
      <OneOf label={`What stays of ${title}`} value={sideOf(value)} onPick={(side) => pick(key, side)} options={options.map((option) => ({ ...option, ...(!may && { not: 'Needs Write' }) }))} />
    </Section>
  );
}

function Lost({ lost, answers }: { lost: readonly { key: string; text: string }[]; answers: Answering }) {
  return (
    <Section title="What you wrote before somebody pushed">
      <Text quiet>These places are different now, so your words are in none of them.</Text>
      {lost.map(({ key, text }) => (
        <Section key={key} quiet title={pathOfKey(key)}>
          <Canvas reason="A few lines of code, to copy" label={`What you wrote in ${pathOfKey(key)}`}><div className="rp-sides"><figure><pre tabIndex={0}><b>{text}</b></pre></figure></div></Canvas>
          <ActRow>
            <Act do={{ label: 'Copy', icon: Copy, does: () => { void copyText(text).then((worked) => say(worked ? 'Copied' : 'This browser does not let us copy it. Select it, and copy it yourself.')); } }} />
            <Act do={{ label: 'Throw it away', icon: Trash2, does: () => { const back = answers.picks.get(key); answers.pick(key, null); say('Thrown away', () => { if (back) answers.pick(key, back); }); } }} />
          </ActRow>
        </Section>
      ))}
    </Section>
  );
}

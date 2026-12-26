// One answer: what was asked then, and what somebody said. It opens like a page, and
// its files open the way files do.

import { load, NodeScreen, toRef, useAddress, useKinds } from '@node-black/app';
import { type Entry, isRef, type NodeRecord, type Part, refInto, refToRecord, Unreachable, useAsk, useClient, useNode } from '@node-black/client';
import { type Acts, EmbedPicture, Go, List, Loading, NotHere, Nothing, say, Section, Text, useWords } from '@node-black/ui';
import { File, Trash2 } from 'lucide-react';
import { type ReactNode, useMemo } from 'react';
import { inWords, namedFiles, numberIn, pathOf, titleOf } from './answers.ts';
import { askedOf, isEmpty, type Question, valueOf } from './model.ts';

/** Takes an answer out, with a way back. */
export function useRemoving(node: Entry): (answer: NodeRecord, done?: () => void) => void {
  const client = useClient();
  return (answer, done) => {
    const it = client.do('call', { ref: node.ref, action: 'remove_answer', on: answer.id, input: {} });
    done?.();
    say(`${titleOf(answer)} was deleted`, it.undo);
  };
}

/** Whichever answer a path or a record leads to. */
export function Below({ node, at }: { node: Entry; at: Exclude<Part, { kind: 'node' }> }) {
  const number = at.kind === 'path' ? numberIn(at.path) : null;
  const byNumber = useAsk('query', number === null ? null : { ref: node.ref, query: { kind: 'answer', only: [{ field: 'at', is: 'equal', value: number }], limit: 1 } });
  const byId = useAsk('get_record', at.kind === 'record' && at.type === 'answer' ? { ref: refToRecord(node.ref, 'answer', at.id) } : null);
  const { data, error } = at.kind === 'path' ? byNumber : byId;
  const found = at.kind === 'path' ? byNumber.data?.items[0] : byId.data?.record;
  const { web } = useKinds();
  const file = at.kind === 'path' && at.path.includes('/') ? web('file')?.screen : undefined;
  if (file && found) {
    const File = load(file);
    return <File node={node} at={at} />;
  }
  if (!found) return <NodeScreen node={node} at={at} panel={null}>{error instanceof Unreachable ? <NotHere name="This answer" /> : data || error || (at.kind === 'path' && number === null) ? <Nothing title="This answer is not there any more">Somebody deleted it. Whoever did can take that back.</Nothing> : <Loading as="page" />}</NodeScreen>;
  return <AnswerPage node={node} answer={found} />;
}

export function AnswerPage({ node, answer }: { node: Entry; answer: NodeRecord }) {
  const address = useAddress();
  const remove = useRemoving(node);
  const back = { to: address(node), name: node.name };
  const may = node.level === 'write' || node.level === 'admin';
  const acts: Acts<Entry> = [{ id: 'answer.remove', label: 'Delete answer', icon: Trash2, not: () => (may ? undefined : 'Needs Write'), does: () => remove(answer, () => { history.back(); }) }];
  return (
    <NodeScreen node={node} title={titleOf(answer)} back={back} panel={null} acts={acts} people={false} room="reading">
      <AnswerText node={node} answer={answer} />
    </NodeScreen>
  );
}

/** Who answered and when, and then what. */
export function AnswerText({ node, answer }: { node: Entry; answer: NodeRecord }) {
  const { weekday, clock } = useWords();
  const { data: people } = useAsk('avatars', { gone: true });
  const by = people?.items.find((one) => one.id === answer.fields.by)?.name;
  const sent = Number(answer.fields.sent ?? 0);
  const files = useMemo(() => namedFiles(answer), [answer]);
  return (
    <>
      <Text quiet>{by ? `${by}, ` : 'Through a link, '}{weekday(sent)} at {clock(sent)}{answer.fields.changed ? ', changed since' : ''}</Text>
      {askedOf(answer).map((one) => (
        <Section key={one.id} title={one.label} quiet><Said node={node} answer={answer} question={one} files={files} /></Section>
      ))}
    </>
  );
}

function Said({ node, answer, question, files }: { node: Entry; answer: NodeRecord; question: Question; files: ReturnType<typeof namedFiles> }): ReactNode {
  const client = useClient();
  const address = useAddress();
  const words = useWords();
  const value = valueOf(answer, question.id);
  if (isEmpty(value)) return <Text quiet>No answer</Text>;
  if (question.type === 'node') return <Chosen at={String(value)} />;
  // What a stranger wrote stays words. It is no Markdown, so it can neither look
  // like a part of the page nor lead anywhere.
  if (question.type !== 'files') return <Lines text={inWords(question, value, words)} />;
  const mine = files.filter((one) => (value as { blob: string }[]).some((each) => each.blob === one.blob));
  const at = (name: string) => ({ kind: 'path' as const, path: `${pathOf(answer)}/${name}` });
  return (
    <>
      <List label={question.label} rows={mine.map((one) => ({ id: one.free, name: one.free, icon: File, to: address(node, { at: at(one.free) }) }))} />
      {mine.filter((one) => /\.(png|jpe?g|gif|webp|avif|svg)$/i.test(one.free)).slice(0, 6).map((one) => (
        <EmbedPicture key={one.free} src={client.wire.address({ ref: refInto(node.ref, at(one.free).path) })} name={one.free} to={address(node, { at: at(one.free) })} instead={null} />
      ))}
    </>
  );
}

/** Plain words, line by line. */
const Lines = ({ text }: { text: string }) => <>{text.split('\n').map((line, i) => <Text key={i}>{line || '\u00a0'}</Text>)}</>;

/** Something they chose. Whoever cannot open it does not learn what it is. */
function Chosen({ at }: { at: string }) {
  const { data, error } = useNode(isRef(at) ? at : null);
  if (error) return <Text quiet>Something that is closed to you, or gone</Text>;
  return data ? <Go to={toRef(data.ref)}>{data.name}</Go> : null;
}

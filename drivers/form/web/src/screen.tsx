// The page of a form: the answers, what it asks, and filling it in.

import { go, KeepHere, type KindScreen, Lately, NodeComments, NodeScreen, useAddress, useMe, useRoute, useTalks, WhoHas, withQuery } from '@node-black/app';
import { type Entry, type NodeRecord, useAsk, useAskAll, useClient, useRecords } from '@node-black/client';
import { Act, type Acts, Browse, type Column, Find, Found, type FoundLine, Loading, Nothing, say, Section, Switch, Tabs, type Thing, useWidth, useWords } from '@node-black/ui';
import { ClipboardCheck, Download, MessageSquare, Trash2 } from 'lucide-react';
import { useCallback, useMemo, useState } from 'react';
import { Below, useRemoving } from './answer.tsx';
import { gist, inWords, titleOf } from './answers.ts';
import { AddQuestion, Around, Questions, useQuestions } from './build.tsx';
import type { Choosable } from './fill.ts';
import { type Asks, type Earlier, Filling } from './filling.tsx';
import { askedOf, filesOf, type Question, valueOf } from './model.ts';

type Side = 'answers' | 'questions' | 'fill';
/** How many answers are asked for at once. */
const PAGE = 200;

export default function FormScreen({ node, at }: KindScreen) {
  return at.kind === 'node' ? <Whole node={node} /> : <Below key={JSON.stringify(at)} node={node} at={at} />;
}

function Whole({ node }: { node: Entry }) {
  const client = useClient();
  const { query } = useRoute();
  const may = node.level === 'write' || node.level === 'admin';
  const { records, loading } = useRecords(node.ref, { kind: 'question', sort: [{ field: 'pos' }], limit: 500 });
  const { records: abouts } = useRecords(node.ref, { kind: 'about', limit: 1 });
  const questions = useQuestions(records);
  const { data: count } = useAsk('tally', { ref: node.ref, query: { kind: 'answer' } });
  const answers = count?.[0]?.count ?? 0;
  const wish = query.get('show');
  // Whoever made it begins with the questions, and later with what came in.
  const side: Side = wish === 'answers' || wish === 'fill' || (wish === 'questions' && may) ? wish : may && answers === 0 ? 'questions' : answers > 0 ? 'answers' : 'fill';
  const talks = useTalks(node.ref);
  const save = () => { const link = document.createElement('a'); link.href = client.wire.address({ ref: `${node.ref}/answers.csv` as Entry['ref'] }, { download: true }); link.download = `${node.name}.csv`; link.click(); };
  return (
    <NodeScreen
      node={node} room={side === 'answers' ? 'normal' : 'reading'}
      // The answers need the room.
      panel={{ name: 'Comments', icon: MessageSquare, count: talks.length, closed: !query.has('comment'), children: <><NodeComments node={node} /><Lately node={node} most={4} /><KeepHere node={node} /><WhoHas node={node} /></> }}
      acts={[{ id: 'form.csv', label: 'Save the answers as CSV', icon: Download, not: () => (answers === 0 ? 'There are none yet' : undefined), does: save }]}
      {...(side === 'questions' && { main: <AddQuestion node={node} questions={questions} /> })}
      {...(side === 'answers' && { tools: <Act quiet do={{ label: 'Save as CSV', icon: Download, not: () => (answers === 0 ? 'There are none yet' : undefined), does: save }} /> })}
    >
      <Tabs label="Form" at={side} onGo={(to: Side) => go(withQuery(query, { show: to }))} tabs={[{ id: 'answers', name: 'Answers', count: answers }, ...(may ? [{ id: 'questions' as const, name: 'Questions' }] : []), { id: 'fill', name: 'Fill in' }]} />
      {side === 'answers' ? <Answers node={node} may={may} count={answers} />
        : side === 'fill' ? <FillIn node={node} questions={questions} />
        : loading && records.length === 0 ? <Loading />
        : <><Questions node={node} questions={questions} may={may} /><Around node={node} about={abouts[0]} /></>}
    </NodeScreen>
  );
}

function FillIn({ node, questions }: { node: Entry; questions: readonly Question[] }) {
  // Not kept from before: somebody may have changed the form since.
  const { data } = useAsk('call', { ref: node.ref, action: 'show_form', input: {} });
  const { data: mine } = useAsk('call', { ref: node.ref, action: 'my_answer', input: {} });
  const kinds = useMemo(() => [...new Set(questions.filter((one) => one.type === 'node').map((one) => one.kind ?? ''))], [questions]);
  const found = useAskAll('find', kinds.map((kind) => ({ kind: kind || null, limit: 500 })));
  const choosable = useMemo((): Choosable => new Map(kinds.map((kind, i) => [kind, (found[i]?.data?.items ?? []).filter((one) => one.level !== null).map((one) => ({ ref: one.ref, name: one.name, note: one.above.map((each) => each.name).join(' / ') }))])), [kinds, found]);
  if (!data) return <Loading as="page" />;
  return <Filling node={node.ref} form={data.reply as Asks} earlier={(mine?.reply as Earlier | null | undefined) ?? undefined} titled={false} choosable={choosable} />;
}

function Answers({ node, may, count }: { node: Entry; may: boolean; count: number }) {
  const client = useClient();
  const address = useAddress();
  const words = useWords();
  const phone = useWidth() === 'phone';
  const [text, setText] = useState('');
  const [limit, setLimit] = useState(PAGE);
  const { records, more, loading } = useRecords(node.ref, { kind: 'answer', sort: [{ field: 'at', down: true }], limit });
  const { data: users } = useAsk('avatars', { gone: true });
  const { data: bell } = useAsk('query', { ref: node.ref, query: { kind: 'bell', limit: 1 } });
  const { data: abouts } = useAsk('query', { ref: node.ref, query: { kind: 'about', limit: 1 } });
  const me = useMe();
  const remove = useRemoving(node);
  const names = useMemo(() => new Map(users?.items.map((one) => [one.id, one.name])), [users]);
  const tells = bell?.items[0]?.fields.on ?? (me !== undefined && abouts?.items[0]?.fields.by === me.user.id);
  const by = useCallback((one: NodeRecord) => names.get(String(one.fields.by ?? '')) ?? 'Through a link', [names]);
  const draw = useCallback((one: NodeRecord): Thing => ({ id: one.id, name: titleOf(one), icon: ClipboardCheck, note: phone ? [words.ago(Number(one.fields.sent)), gist(one, words)].filter(Boolean).join(' · ') : undefined }), [phone, words]);
  // What was asked last, in columns, as far as there is room.
  const shown = useMemo(() => (records[0] ? askedOf(records[0]).filter((one) => one.type !== 'node' && one.type !== 'long_text').slice(0, 4).filter((one) => records.some((each) => { const said = inWords(one, valueOf(each, one.id), words); return said !== '' && said !== titleOf(each); })) : []), [records, words]);
  const columns = useMemo((): Column<NodeRecord>[] => [
    ...shown.map((one, i): Column<NodeRecord> => ({ id: one.id, name: one.label, matters: 6 - i, of: (each) => inWords(one, valueOf(each, one.id), words) })),
    { id: 'files', name: 'Files', size: 'number', matters: 2, of: (one) => filesOf(one).length || '' },
    { id: 'by', name: 'By', matters: 7, of: by },
    { id: 'sent', name: 'Sent', size: 'short', matters: 9, of: (one) => words.ago(Number(one.fields.sent)) },
  ], [shown, by, words]);
  const acts: Acts<NodeRecord> = [{ id: 'answer.remove', label: 'Delete', icon: Trash2, not: () => (may ? undefined : 'Needs Write'), does: (one) => remove(one) }];
  const many: Acts<readonly NodeRecord[]> = [{ id: 'answers.remove', label: 'Delete', icon: Trash2, not: () => (may ? undefined : 'Needs Write'), does: (all) => {
    const it = client.do('call_all', { ref: node.ref, calls: all.map((one) => ({ action: 'remove_answer', on: one.id, input: {} })) });
    say(`${all.length} answers were deleted`, it.undo);
  } }];
  const open = (id: string) => address(node, { at: { kind: 'record', type: 'answer', id } });
  const tell = <Section><Switch name="Tell me when one arrives" on={tells === true} onSwitch={(on) => { client.do('call', { ref: node.ref, action: 'tell_me', input: { on } }); }} /></Section>;
  if (count === 0 && !loading) return <><Nothing title="No answers yet">{node.level === 'admin' ? 'Share it with people here, or make a link for anybody.' : 'They are listed here as they arrive.'}</Nothing>{tell}</>;
  return (
    <>
      <Find label="Search the answers" value={text} onFind={setText} />
      {text.trim() ? <Hits node={node} text={text} open={open} />
        : records.length === 0 ? <Loading />
        : <Browse label="Answers" things={records} draw={draw} columns={columns} acts={acts} many={many} swipe={{ left: 'answer.remove' }} group={(one) => words.heading(Number(one.fields.sent))} onOpen={(one) => go(open(one.id))} onEnd={() => { if (more) setLimit(limit + PAGE); }} />}
      {tell}
    </>
  );
}

function Hits({ node, text, open }: { node: Entry; text: string; open: (id: string) => string }) {
  const { data } = useAsk('search', { text, under: node.ref, limit: 50 });
  if (!data) return <Loading />;
  const mark = '#answer/';
  const lines = data.items.flatMap((one): FoundLine[] => {
    const at = one.ref.indexOf(mark);
    return at < 0 ? [] : [{ id: one.ref, name: one.title, marks: one.title_marks, text: one.text, textMarks: one.marks, icon: ClipboardCheck, to: open(decodeURIComponent(one.ref.slice(at + mark.length))), ...(one.when !== null && { at: one.when }) }];
  });
  return lines.length > 0 ? <Found label="Answers that were found" lines={lines} /> : <Nothing title={`No answer has “${text.trim()}” in it`} />;
}

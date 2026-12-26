// Files as each program writes them. Every name and password is made up.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cellsOf, read, toBitwarden, toCsv, Unread } from '../src/bring.ts';
import { type Entry, sent } from '../src/entries.ts';

const one = (name: string, text: string) => { const got = read(name, text); return { from: got.from, left: got.left, entries: got.entries.map(sent) }; };

test('what browsers and Apple write', () => {
  assert.deepEqual(one('Chrome Passwords.csv', 'name,url,username,password,note\nharbor.example.org,https://harbor.example.org/in,sam,"a,""b""\nc",Berth 12\n'), {
    from: 'Chrome or Edge', left: [], entries: [{ sort: 'login', title: 'harbor.example.org', user: 'sam', addresses: ['https://harbor.example.org/in'], password: 'a,"b"\nc', notes: 'Berth 12' }],
  });
  assert.deepEqual(one('Passwords.csv', '\uFEFFTitle,URL,Username,Password,Notes,OTPAuth\r\nHarbor,https://harbor.example.org/,sam,hunter2,,otpauth://totp/x?secret=JBSWY3DPEHPK3PXP\r\n').entries, [
    { sort: 'login', title: 'Harbor', user: 'sam', addresses: ['https://harbor.example.org/'], password: 'hunter2', totp: 'otpauth://totp/x?secret=JBSWY3DPEHPK3PXP' },
  ]);
  const firefox = one('logins.csv', '"url","username","password","httpRealm","formActionOrigin","guid","timeCreated","timeLastUsed","timePasswordChanged"\n"https://www.harbor.example.org","sam","hunter2",,"https://harbor.example.org","{1}","1","2","3"\n');
  assert.deepEqual([firefox.from, firefox.entries[0]?.title, firefox.entries[0]?.fields], ['Firefox', 'harbor.example.org', undefined]);
});

test('what 1Password and Bitwarden write as CSV', () => {
  const onePassword = one('export.csv', 'Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes,Member number\nHarbor,https://harbor.example.org,sam,hunter2,not a code!,true,false,Work,,77\n');
  assert.deepEqual(onePassword, {
    from: '1Password', left: [{ what: 'marks such as favorite', many: 1 }],
    // A secret that makes no codes, and a column nobody knows, are still there.
    entries: [{ sort: 'login', title: 'Harbor', section: 'Work', user: 'sam', addresses: ['https://harbor.example.org'], password: 'hunter2', fields: [{ name: 'Member number', value: '77', hidden: true }, { name: 'One-time code', value: 'not a code!', hidden: true }] }],
  });
  const bitwarden = one('bitwarden.csv', 'folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\nWork,,login,Harbor,,"PIN: 9041\nBerth: 12",0,"https://a.example.org,https://b.example.org/?x=1,2",sam,hunter2,JBSWY3DPEHPK3PXP\n,,note,Gate,Turn left,,0,,,,\n');
  assert.equal(bitwarden.from, 'Bitwarden');
  assert.deepEqual(bitwarden.entries, [
    { sort: 'login', title: 'Harbor', section: 'Work', user: 'sam', addresses: ['https://a.example.org', 'https://b.example.org/?x=1,2'], password: 'hunter2', totp: 'JBSWY3DPEHPK3PXP', fields: [{ name: 'PIN', value: '9041', hidden: true }, { name: 'Berth', value: '12', hidden: true }] },
    { sort: 'note', title: 'Gate', notes: 'Turn left' },
  ]);
});

const KEY = { credentialId: 'c1', keyType: 'public-key', keyAlgorithm: 'ECDSA', keyCurve: 'P-256', keyValue: 'MIGH-private', rpId: 'harbor.example.org', userHandle: 'dXNlcg', userName: 'sam', counter: '0', rpName: 'Harbor', userDisplayName: 'Sam', discoverable: 'true', creationDate: '2026-01-01T00:00:00.000Z' };
const BITWARDEN = JSON.stringify({
  encrypted: false, folders: [{ id: 'f1', name: 'Work' }], items: [
    { type: 1, name: 'Harbor', folderId: 'f1', notes: 'mind the gap', fields: [{ name: 'Berth', value: '12', type: 0 }, { name: 'PIN', value: '9041', type: 1 }], login: { uris: [{ match: null, uri: 'https://harbor.example.org' }], username: 'sam', password: 'hunter2', totp: 'JBSWY3DPEHPK3PXP', fido2Credentials: [KEY] }, passwordHistory: [{ password: 'old', lastUsedDate: 'x' }] },
    { type: 1, name: 'Only a passkey', login: { username: 'sam', password: null, fido2Credentials: [KEY, { ...KEY, credentialId: 'c2' }] } },
    { type: 2, name: 'Gate', notes: 'Turn left' },
    { type: 3, name: 'Card', card: { cardholderName: 'Sam Reed', number: '4111', code: '123', brand: null } },
    { type: 1, name: 'Thrown away', deletedDate: '2026-01-01', login: { password: 'x' } },
  ],
});

test('what Bitwarden writes as JSON, with passkeys', () => {
  const { from, entries, left } = read('bitwarden.json', BITWARDEN);
  assert.equal(from, 'Bitwarden');
  assert.deepEqual(left, [{ what: 'earlier passwords', many: 1 }, { what: 'entries from its trash', many: 1 }]);
  assert.deepEqual(entries.map((it) => [it.sort, it.title]), [['login', 'Harbor'], ['passkey', 'Only a passkey'], ['passkey', 'Only a passkey'], ['note', 'Gate'], ['note', 'Card']]);
  assert.deepEqual(entries[0]?.passkey, { site: 'harbor.example.org', ...KEY });
  assert.deepEqual(entries[4]?.fields, [{ name: 'Cardholder name', value: 'Sam Reed', hidden: true }, { name: 'Number', value: '4111', hidden: true }, { name: 'Code', value: '123', hidden: true }]);
});

test('what goes out comes back in', () => {
  const { entries } = read('bitwarden.json', BITWARDEN);
  let count = 0;
  const again = read('again.json', toBitwarden(entries, () => String(count++).padStart(32, '0')));
  assert.deepEqual(again.entries.map(sent), entries.map(sent));
  const plain: Entry[] = [{ sort: 'login', title: 'A "b", c', user: ' sam', password: '=1+1\n,"', addresses: ['https://x.example.org'], notes: 'two\nlines', totp: 'JBSWY3DPEHPK3PXP' }];
  assert.deepEqual(read('x.csv', toCsv(plain)).entries.map(sent), plain.map(sent));
});

test('variables come from a file of them', () => {
  assert.deepEqual(one('.env.local', '# x\nPORT=1\nexport A="b c"\nPORT=2\n'), { from: 'a .env file', left: [{ what: 'variables that a later one replaces', many: 1 }], entries: [{ sort: 'variable', title: 'A', value: 'b c' }, { sort: 'variable', title: 'PORT', value: '2' }] });
});

test('what cannot be read says why, and never what is in it', () => {
  const secret = 'hunter1';
  for (const [name, text] of [['x.json', `{"items": [{"login": "${secret}"`], ['x.json', JSON.stringify({ encrypted: true, data: secret })], ['x.json', JSON.stringify([secret])], ['x.csv', `a,b\n${secret},${secret}`], ['x.csv', `name,password\nx,"${secret}`], ['x.csv', secret], ['.env', secret], ['x.csv', '']] as const) {
    assert.throws(() => read(name, text), (e: Error) => e instanceof Unread && !e.message.includes(secret), `${name} ${text}`);
  }
  assert.deepEqual(cellsOf('a;b\r\n1;"2;3"\r\n\r\n'), [['a', 'b'], ['1', '2;3']]);
});

test('one odd entry does not keep the others out, and nothing goes without a word', () => {
  // A name that every object in JavaScript has.
  assert.deepEqual(one('x.csv', 'title,password,constructor,__proto__\nHarbor,p,one,two\n').entries[0]?.fields, [{ name: 'constructor', value: 'one', hidden: true }, { name: '__proto__', value: 'two', hidden: true }]);
  // More cells than names, such as from a comma that nobody put in quotes.
  assert.deepEqual(one('x.csv', 'title,password\nHarbor,p,q\n').entries[0]?.fields, [{ name: 'Column 3', value: 'q', hidden: true }]);
  const [long, tags, far] = ['t'.repeat(600), 'Work, '.repeat(30).trim(), `data:text/html,${'x'.repeat(5000)}`];
  const got = one('x.csv', `title,password,tags,url\n${long},p,"${tags}","${far}"\nQuay,p,,\n"Book",p,,"${'y'.repeat(300_000)}"\n`);
  assert.deepEqual(got.left, [{ what: 'entries that are too large', many: 1 }]);
  assert.deepEqual(got.entries, [
    { sort: 'login', title: long.slice(0, 500), section: tags.slice(0, 100), password: 'p', fields: [{ name: 'All of the title', value: long, hidden: true }, { name: 'All of the section', value: tags, hidden: true }, { name: 'Other addresses', value: far, hidden: true }] },
    { sort: 'login', title: 'Quay', password: 'p' },
  ]);
  const many = JSON.stringify({ items: [{ name: 'Many', login: { password: 'p' }, fields: Array.from({ length: 300 }, (_, i) => ({ name: `f${i}`, value: String(i), type: 0 })) }] });
  const fields = one('x.json', many).entries[0]?.fields as { name: string; value: string }[];
  assert.deepEqual([fields.length, fields.at(-1)?.name, fields.at(-1)?.value.split('\n').length], [200, 'Other fields', 101]);
  assert.deepEqual(one('.env', `${'A'.repeat(300)}=1\nB=2\n`), { from: 'a .env file', left: [{ what: 'entries that are too large', many: 1 }], entries: [{ sort: 'variable', title: 'B', value: '2' }] });
});

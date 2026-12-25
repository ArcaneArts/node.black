// Runs what `cargo test --workspace` runs, several groups at a time. One after the
// other they took 18 minutes on our machine, and it mostly waited.
//   node .github/ready/tests.mjs
import { spawn } from 'node:child_process';
import { dirname } from 'node:path';

const AT_ONCE = Number(process.env.TESTS_AT_ONCE ?? 6);
// The longest first, so that nothing long is left for the end.
const LONG = ['safe', 'git', 'driver', 'nbk_sync', 'sync', 'nbk_store', 'attack', 'mail'];

const run = (command, args, options = {}) => new Promise((done) => {
  const child = spawn(command, args, { stdio: ['ignore', 'pipe', options.show ? 'inherit' : 'pipe'], ...options });
  const out = [];
  child.stdout.on('data', (some) => out.push(some));
  child.stderr?.on('data', (some) => out.push(some));
  child.on('error', (error) => done({ code: 1, out: String(error) }));
  child.on('close', (code) => done({ code, out: Buffer.concat(out).toString() }));
});

const built = await run('cargo', ['test', '--workspace', '--locked', '--no-run', '--message-format=json-render-diagnostics'], { show: true });
if (built.code !== 0) process.exit(1);

const groups = built.out.split('\n').filter((line) => line.startsWith('{')).map((line) => JSON.parse(line))
  .filter((made) => made.reason === 'compiler-artifact' && made.profile.test && made.executable)
  .map((made) => ({ name: `${dirname(made.manifest_path).split('/').slice(-2).join('/')} ${made.target.name}`, target: made.target.name, program: made.executable, folder: dirname(made.manifest_path) }));
const place = (group) => { const at = LONG.indexOf(group.target); return at < 0 ? LONG.length : at; };
groups.sort((a, b) => place(a) - place(b));
if (!groups.length) throw new Error('cargo named no tests');

const failed = [];
const began = Date.now();
const waiting = [...groups];
await Promise.all(Array.from({ length: AT_ONCE }, async () => {
  for (let group = waiting.shift(); group; group = waiting.shift()) {
    const start = Date.now();
    const { code, out } = await run(group.program, [], { cwd: group.folder, env: { ...process.env, CARGO_MANIFEST_DIR: group.folder } });
    const took = ((Date.now() - start) / 1000).toFixed(0);
    const sum = out.match(/test result: .*/g)?.at(-1) ?? 'ended without a result';
    console.log(`${code === 0 ? ' ok ' : 'FAIL'} ${took.padStart(4)} s  ${group.name}: ${sum.replace('test result: ', '')}`);
    if (code !== 0) { failed.push(group.name); console.log(out); }
  }
}));

const words = await run('cargo', ['test', '--workspace', '--locked', '--doc', '--no-fail-fast']);
if (words.code !== 0) { failed.push('examples in the documentation'); console.log(words.out); }
console.log(`${groups.length} groups in ${((Date.now() - began) / 1000).toFixed(0)} s, ${failed.length} failed${failed.length ? `: ${failed.join(', ')}` : ''}`);
process.exit(failed.length ? 1 : 0);

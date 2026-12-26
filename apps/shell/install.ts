// Builds the phone apps and puts them on a phone of this computer, in one line:
//
//   node apps/shell/install.ts iphone            all of them, on the simulator that is open, or on a new one
//   node apps/shell/install.ts android           all of them, on the emulator that runs
//   node apps/shell/install.ts iphone chat mail  only these
//
// The first time takes a while, because everything is compiled. After that it is about a minute for
// each app. It needs what `app.ts` needs, and no account. It never touches a real phone, also not one
// that hangs on the cable.

import { spawnSync } from 'node:child_process';
import { existsSync, readdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

const shell = import.meta.dirname;
const [phone = '', ...only] = process.argv.slice(2);
/** Where `nbk demo` listens. An emulator has a `localhost` of its own, so it is led there. */
const DEMO = 4748;

function ask(command: string, ...args: string[]): string {
  const done = spawnSync(command, args, { encoding: 'utf8' });
  if (done.error) throw done.error;
  if (done.status !== 0) throw new Error(`${command} ${args.join(' ')}\n${done.stderr}`);
  return done.stdout.trim();
}

/** Finds or starts a phone, and says how an app gets on it. */
const phones = {
  iphone() {
    const all = () => Object.values((JSON.parse(ask('xcrun', 'simctl', 'list', 'devices', 'available', '--json')) as { devices: Record<string, { udid: string; name: string; state: string }[]> }).devices).flat();
    let one = all().find(({ state }) => state === 'Booted') ?? all().find(({ name }) => name === 'node.black');
    if (!one) {
      const kinds = ask('xcrun', 'simctl', 'list', 'devicetypes').split('\n').filter((line) => line.startsWith('iPhone'));
      const kind = /\((com\.apple\.\S+)\)/.exec(kinds.at(-1) ?? '')?.[1] ?? 'iPhone 17';
      one = { udid: ask('xcrun', 'simctl', 'create', 'node.black', kind), name: 'node.black', state: 'Shutdown' };
    }
    const { udid, name } = one;
    ask('xcrun', 'simctl', 'bootstatus', udid, '-b');
    ask('open', '-g', '-a', 'Simulator');
    return { name, put: (_app: string, made: string) => ask('xcrun', 'simctl', 'install', udid, made) };
  },
  android() {
    const sdk = process.env['ANDROID_HOME'] ?? join(homedir(), process.platform === 'darwin' ? 'Library/Android/sdk' : 'Android/Sdk');
    const own = join(sdk, 'platform-tools', 'adb');
    const adb = existsSync(own) ? own : 'adb';
    // Real phones are in this list too, and an app that is replaced there loses what it keeps.
    const name = ask(adb, 'devices').split('\n').map((line) => line.split('\t')).find(([one = '', state]) => one.startsWith('emulator-') && state === 'device')?.[0];
    if (!name) throw new Error('No emulator is running. Start one in Android Studio.');
    ask(adb, '-s', name, 'reverse', `tcp:${DEMO}`, `tcp:${DEMO}`);
    return {
      name,
      put(app: string, made: string) {
        if (spawnSync(adb, ['-s', name, 'install', '-r', made]).status === 0) return;
        // Android replaces an app only with one that was signed with the same key, so not with one from another computer.
        spawnSync(adb, ['-s', name, 'uninstall', `black.node.${app}`]);
        ask(adb, '-s', name, 'install', made);
      },
    };
  },
}[phone];

if (!phones) {
  console.error('Usage: node apps/shell/install.ts <iphone | android> [app…]');
  process.exit(2);
}
const apps = readdirSync(join(shell, '..')).filter((one) => existsSync(join(shell, '..', one, 'tauri.conf.json')) && (only.length === 0 || only.includes(one)));
const { name, put } = phones();
for (const app of apps) {
  console.log(`${app} …`);
  const built = spawnSync('node', [join(shell, 'app.ts'), app, phone], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 1 << 28 });
  if (built.status !== 0) throw new Error(`${app} could not be built\n${built.stderr.slice(-4000)}`);
  put(app, built.stdout.trim().split('\n').at(-1) ?? '');
}
console.log(`${apps.length === 1 ? 'It is' : 'They are'} on "${name}". Start the demo with "nbk demo", open an app, and give it the address localhost:${DEMO}.`);

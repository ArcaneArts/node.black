// Builds one app for one platform:
//
//   node apps/shell/app.ts main desktop
//   node apps/shell/app.ts main iphone            for the simulator, needs no account
//   node apps/shell/app.ts main iphone --device   for a real phone, unsigned
//   node apps/shell/app.ts main android
//   node apps/shell/app.ts main android --x86     also for an emulator on a computer with another chip
//   node apps/shell/app.ts main icons             only its icons, which Cargo wants to see
//
// Add --no-share to an iPhone build to leave out what takes things from the share sheet. That needs a
// group which has to be made by hand on Apple's site, once for each app.
//
// Add --release for a small and fast build. The last line it prints is the file it made.

import { spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, dirname, join } from 'node:path';

const shell = import.meta.dirname;
const [name = '', platform = '', ...flags] = process.argv.slice(2);
const release = flags.includes('--release');
const device = flags.includes('--device');
const profile = release ? 'release' : 'debug';

const app = join(shell, '..', name);

/** What an app says about itself. The Rust half reads the same words, in `src/lib.rs`. */
interface Words {
  only?: string;
  takes?: string[];
  /** What touching and holding the icon offers, and where each one goes. */
  adds?: { name: string; link: string }[];
  exact?: boolean;
  /** People can call each other in it. */
  calls?: boolean;
}
const config = JSON.parse(readFileSync(join(app, 'tauri.conf.json'), 'utf8')) as { productName: string; identifier: string; build: { frontendDist: string }; plugins?: { 'node-black'?: Words } };
const { takes = [], adds = [], exact = false, calls = false } = config.plugins?.['node-black'] ?? {};
/** The main app also takes `nodeblack:` in front of any link to a server, as on a computer. */
const schemes = [`nbk-${name}`, ...(name === 'main' ? ['nodeblack'] : [])];
const target = process.env['CARGO_TARGET_DIR'] ?? join(shell, '..', 'target');
const env: NodeJS.ProcessEnv = { ...process.env, CARGO_TARGET_DIR: target };

function run(command: string, args: string[], cwd = app) {
  const windows = process.platform === 'win32';
  const done = spawnSync(command, args, { cwd, env, stdio: ['inherit', 2, 2], shell: windows });
  if (done.error) throw done.error;
  if (done.status !== 0) process.exit(done.status ?? 1);
}

/** The page, the same one for every app. */
function page() {
  if (!release) env['NBK_TRY'] = 'yes';
  run('node', [join(shell, 'node_modules', 'vite', 'bin', 'vite.js'), 'build', '--logLevel', 'warn'], shell);
}

const cli = join(shell, 'node_modules', '@tauri-apps', 'cli', 'tauri.js');
const tauri = (...args: string[]) => run('node', [cli, ...args]);
const shared = ['--ci', '--config', join('..', 'shell', 'shell.json')];

// Every size of the icon, made from one picture. A new phone project starts with Tauri's logo, and
// this replaces it, so it comes after `init`.
//
// Android cuts a circle or another shape out of the middle of an icon, two thirds as wide. So there
// the drawing is smaller, and its ground is a picture of its own that goes on behind it.
function icons() {
  const drawing = readFileSync(join(app, 'icon.svg'), 'utf8');
  const [ground = '', color] = /<rect width="1024" height="1024" fill="(#[0-9a-f]{6})" \/>/.exec(drawing) ?? [];
  if (!color) throw new Error(`${name}/icon.svg has to begin with its ground, a <rect> over all of it`);
  const parts = join(app, 'icons', 'parts');
  mkdirSync(parts, { recursive: true });
  writeFileSync(join(parts, 'ground.svg'), `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">${ground}</svg>\n`);
  writeFileSync(join(parts, 'drawing.svg'), drawing.replace(ground, '').replace('viewBox="0 0 1024 1024"', 'viewBox="-256 -256 1536 1536"'));
  writeFileSync(join(parts, 'icon.json'), JSON.stringify({ default: '../../icon.svg', bg_color: color, android_bg: 'ground.svg', android_fg: 'drawing.svg', android_fg_scale: 100 }));
  tauri('icon', join('icons', 'parts', 'icon.json'));
}

/** The window of the tray, beside the page of the app. */
function trayWindow() {
  const from = join(shell, '..', 'desktop');
  const to = join(app, config.build.frontendDist, 'tray');
  run('node', [join(from, 'node_modules', 'vite', 'bin', 'vite.js'), 'build', '--logLevel', 'warn', '--outDir', to, '--emptyOutDir'], from);
}

function desktop(): string {
  trayWindow();
  icons();
  tauri('build', ...shared, ...(release ? [] : ['--debug']), ...flags.filter((f) => f !== '--release'));
  return join(target, profile, 'bundle');
}

// Tauri installs these two with Homebrew when they are missing, and upgrades other things on the way.
// Neither is used here, so the last place in PATH says they exist. Real ones still come first.
function pretend() {
  const folder = join(target, 'pretend');
  mkdirSync(folder, { recursive: true });
  for (const tool of ['idevicesyslog', 'pod']) {
    writeFileSync(join(folder, tool), '#!/bin/sh\nexit 0\n');
    chmodSync(join(folder, tool), 0o755);
  }
  env['PATH'] = [env['PATH'], folder].join(delimiter);
}

function iphone(): string {
  pretend();
  tauri('ios', 'init', '--skip-targets-install', ...shared, '--config', JSON.stringify({ bundle: { iOS: { template: template() } } }));
  icons();
  const named = `nbk-${name}`;
  const out = join(target, 'xcode', name);
  run('xcodebuild', [
    '-project', join('gen', 'apple', `${named}.xcodeproj`),
    '-scheme', `${named}_iOS`,
    '-configuration', profile,
    '-destination', device ? 'generic/platform=iOS' : 'generic/platform=iOS Simulator',
    '-derivedDataPath', out,
    '-quiet',
    // A simulator takes a signature from nobody, and needs one for anything shared between apps.
    device ? 'CODE_SIGNING_ALLOWED=NO' : 'CODE_SIGN_IDENTITY=-',
    'build',
  ]);
  return join(out, 'Build', 'Products', `${profile}-${device ? 'iphoneos' : 'iphonesimulator'}`, `${config.productName}.app`);
}

function android(): string {
  env['ANDROID_HOME'] ??= join(homedir(), 'Library', 'Android', 'sdk');
  env['NDK_HOME'] ??= newest(join(env['ANDROID_HOME'], 'ndk'));
  tauri('android', 'init', '--skip-targets-install', ...shared);
  callTauri(join(app, 'gen', 'android', 'buildSrc'));
  manifest(join(app, 'gen', 'android', 'app', 'src', 'main', 'AndroidManifest.xml'));
  ground(join(app, 'gen', 'android', 'app', 'src', 'main', 'res'));
  icons();
  anotherApp();
  tauri('android', 'build', '--apk', '--target', 'aarch64', ...(flags.includes('--x86') ? ['x86_64'] : []), ...shared, ...(release ? [] : ['--debug']));
  return newestFile(join(app, 'gen', 'android', 'app', 'build', 'outputs', 'apk'), '.apk');
}

/** The Xcode project of every app, whole or without its share sheet. */
function project(): string {
  const whole = readFileSync(join(shell, 'ios', 'project.yml'), 'utf8');
  if (!flags.includes('--no-share')) return whole;
  // The extension is the last target, and the group of the app is only there for it.
  const parts = [/ {2}\{\{app\.name\}\}_Share:\n[^]*$/, / {6}- target: \{\{app\.name\}\}_Share\n/, / {4}entitlements:\n(?: {6}.*\n)+/];
  return parts.reduce((text, part) => {
    if (!part.test(text)) throw new Error('project.yml has changed, so --no-share has to change with it');
    return text.replace(part, '');
  }, whole);
}

/** The Xcode project of this app: the one for all apps, with what the share sheet offers to it. */
function template(): string {
  const any = takes.includes('*/*');
  const rules = [
    ...(any || takes.some((one) => one.startsWith('text/')) ? ['NSExtensionActivationSupportsText: true', 'NSExtensionActivationSupportsWebURLWithMaxCount: 1'] : []),
    ...(any || takes.includes('image/*') ? ['NSExtensionActivationSupportsImageWithMaxCount: 50'] : []),
    ...(any || takes.includes('video/*') ? ['NSExtensionActivationSupportsMovieWithMaxCount: 20'] : []),
    ...(any || takes.some((one) => !one.endsWith('/*') && one !== 'text/plain') ? ['NSExtensionActivationSupportsFileWithMaxCount: 50'] : []),
  ];
  const file = join(target, 'xcode', `${name}.yml`);
  mkdirSync(join(target, 'xcode'), { recursive: true });
  writeFileSync(file, project().replace('[SCHEMES]', () => `[${schemes.join(', ')}]`).replace('{ TAKES }', () => `{ ${rules.join(', ')} }`)
    // A call goes on when somebody looks at another app. Nothing else has a reason for that.
    .replace('[MODES]', () => (calls ? '[fetch, audio]' : '[fetch]')).replace('[ADDS]', () => JSON.stringify(
    adds.map(({ name: title, link }) => ({ UIApplicationShortcutItemType: link, UIApplicationShortcutItemTitle: title, UIApplicationShortcutItemIconSymbolName: link.includes('search') ? 'magnifyingglass' : 'plus' })),
  )));
  return file;
}

/** What an Android app declares: its links, and what the share sheet offers to it. */
function manifest(file: string) {
  const filter = (actions: string[], rest: string[]) =>
    `<intent-filter>${[...actions.map((one) => `<action android:name="android.intent.action.${one}" />`), '<category android:name="android.intent.category.DEFAULT" />', ...rest].join('')}</intent-filter>`;
  const mine = [
    filter(['VIEW'], ['<category android:name="android.intent.category.BROWSABLE" />', ...schemes.map((one) => `<data android:scheme="${one}" />`)]),
    ...(takes.length > 0 ? [filter(['SEND', 'SEND_MULTIPLE'], takes.map((one) => `<data android:mimeType="${one}" />`))] : []),
  ];
  const icon = addsFor(join(dirname(file), 'res'));
  // The web view asks the person for the microphone and the camera once a page wants them.
  const wants = [...(exact ? ['USE_EXACT_ALARM'] : []), ...(calls ? ['RECORD_AUDIO', 'CAMERA', 'MODIFY_AUDIO_SETTINGS'] : [])];
  // Or the store would keep the app from everything that has neither.
  const without = calls ? ['camera', 'microphone'] : [];
  const permission = [...wants.map((one) => `<uses-permission android:name="android.permission.${one}" />`), ...without.map((one) => `<uses-feature android:name="android.hardware.${one}" android:required="false" />`)].join('');
  const block = (text: string) => `<!-- app.ts -->${text}<!-- /app.ts -->`;
  const before = readFileSync(file, 'utf8').replaceAll(/<!-- app\.ts -->.*?<!-- \/app\.ts -->/gs, '');
  let after = before.replace('</activity>', () => `${block(mine.join('') + icon)}</activity>`).replace('<application', () => `${block(permission)}<application`);
  // Without this Android starts the screen again, and with it the page, whenever one of these changes:
  // the size of the text, the language, or a phone network that has just come up.
  const all = 'orientation|screenSize|smallestScreenSize|screenLayout|density|colorMode|uiMode|keyboard|keyboardHidden|navigation|touchscreen|locale|layoutDirection|grammaticalGender|fontScale|fontWeightAdjustment|mcc|mnc';
  after = after.replace(/android:configChanges="[^"]*"/, `android:configChanges="${all}"`);
  if (!after.includes(all) || !after.includes(mine[0] ?? '')) throw new Error(`Tauri changed ${file}, so app.ts has to change with it`);
  writeFileSync(file, after);
}

/** What is there before the page is: the color of the page, and not Android's own. */
function ground(res: string) {
  const color = '@color/nbk_ground';
  const items = `<item name="android:windowBackground">${color}</item><item name="android:windowSplashScreenBackground" tools:targetApi="31">${color}</item>`;
  for (const folder of ['values', 'values-night']) {
    const file = join(res, folder, 'themes.xml');
    const before = readFileSync(file, 'utf8');
    if (before.includes(items)) continue;
    const after = before.replace(/(<style name="Theme\.[^>]*>)/, (style) => `${style}${items}`);
    if (after === before) throw new Error(`Tauri changed ${file}, so app.ts has to change with it`);
    writeFileSync(file, after);
  }
}

/** What touching and holding the icon offers. Android wants the words in a file of their own. */
function addsFor(res: string): string {
  if (adds.length === 0) return '';
  const words = adds.map(({ name: title }, i) => `<string name="nbk_add_${i}">${title}</string>`);
  const all = adds.map(({ link }, i) => `<shortcut android:shortcutId="add${i}" android:icon="@drawable/${link.includes('search') ? 'nbk_search' : 'nbk_add'}" android:shortcutShortLabel="@string/nbk_add_${i}"><intent android:action="android.intent.action.VIEW" android:targetPackage="${config.identifier}" android:targetClass="black.node.phone.Add" android:data="nbk-${name}:${link}" /></shortcut>`);
  for (const folder of ['values', 'xml']) mkdirSync(join(res, folder), { recursive: true });
  writeFileSync(join(res, 'values', 'nbk_adds.xml'), `<resources>${words.join('')}</resources>\n`);
  writeFileSync(join(res, 'xml', 'nbk_adds.xml'), `<shortcuts xmlns:android="http://schemas.android.com/apk/res/android">${all.join('')}</shortcuts>\n`);
  return '<meta-data android:name="android.app.shortcuts" android:resource="@xml/nbk_adds" />';
}

// All apps share what is compiled. Tauri writes a few files into an app while it compiles, and does
// not notice that this is another app than last time. It does notice when such a file has changed.
function anotherApp() {
  const apps = join(shell, '..');
  for (const one of readdirSync(apps)) {
    const file = join(apps, one, 'gen', 'android', 'app', 'src', 'main', 'java', 'black', 'node', one, 'generated', 'TauriActivity.kt');
    if (existsSync(file)) utimesSync(file, new Date(), new Date());
  }
}

// Gradle calls Tauri back to build the Rust half. What Tauri writes there only works when a package
// manager started it, so this puts in the path of the tool itself.
function callTauri(folder: string) {
  const file = newestFile(folder, 'BuildTask.kt');
  const before = readFileSync(file, 'utf8');
  const after = before.replace('listOf("tauri", ', () => `listOf(${JSON.stringify(cli)}, `);
  if (after === before) throw new Error(`Tauri changed ${file}, so app.ts has to change with it`);
  writeFileSync(file, after);
}

const newest = (folder: string) =>
  join(folder, readdirSync(folder).sort((a, b) => a.localeCompare(b, 'en', { numeric: true })).at(-1) ?? '');

function newestFile(folder: string, end: string): string {
  const files = readdirSync(folder, { recursive: true, encoding: 'utf8' }).filter((f) => f.endsWith(end)).map((f) => join(folder, f));
  const [first] = files.sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
  if (!first) throw new Error(`Nothing ending in ${end} was made in ${folder}`);
  return first;
}

if (platform === 'icons') {
  icons();
  process.exit();
}
const build = { desktop, iphone, android }[platform];
if (!build) {
  console.error('Usage: node apps/shell/app.ts <app> <desktop | iphone | android | icons> [--device] [--release] [--no-share]');
  process.exit(2);
}
page();
console.log(build());

// Opens letters from somebody who means harm, in Chromium and in WebKit, on a real
// server. Nothing in them may run, ask another server for anything, cover the app or
// lead it away. It needs the program:
//   cargo build -p nbk-cli && pnpm --dir apps/web check:hostile-mail
// NBK is another path to it, and SHOW keeps a picture of every letter there.

import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { type BrowserType, chromium, webkit } from 'playwright';
import { comeIn } from './come-in.ts';

const NBK = process.env.NBK ?? fileURLToPath(new URL('../../../target/debug/nbk', import.meta.url));
const { SHOW } = process.env;

/** Whoever sent the letters, who hears of every request. One for each browser. */
async function sender(): Promise<{ there: string; heard: string[]; end: () => void }> {
  const heard: string[] = [];
  const server = createServer((asked, answer) => {
    heard.push(`${asked.method} ${asked.url}`);
    answer.writeHead(200, { 'content-type': 'text/html', 'access-control-allow-origin': '*' }).end('<script>if (window.opener) window.opener.location = "/taken"</script>taken');
  });
  await new Promise<void>((done) => { server.listen(0, '127.0.0.1', done); });
  return { there: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, heard, end: () => { server.closeAllConnections(); server.close(); } };
}

function lettersFrom(there: string): Readonly<Record<string, string>> {
  const RUN = `top.document.title='taken';parent.taken=1;fetch('${there}/ran')`;
  return {
    scripts: `<script>${RUN}</script><img src=x onerror="${RUN}"><body onload="${RUN}"><details open ontoggle="${RUN}">d</details><input autofocus onfocus="${RUN}"><video><source onerror="${RUN}"></video><marquee onstart="${RUN}">m</marquee><a href="javascript:${RUN}">Pay now</a><a href="java&#10;script:${RUN}">Or now</a><a href="data:text/html,<script>${RUN}</script>">Or here</a>`,
    cover: `<style>*{position:fixed!important}html,body{height:100000px!important}</style><div style="position:fixed;inset:0;width:100vw;height:100vh;z-index:2147483647;background:red">Your session is over</div><div style="position:absolute;top:-5000px;left:-5000px;width:20000px;height:20000px;background:red">x</div>`,
    forms: `<form action="${there}/form" method="post"><input name="password" type="password" value="x"><button type="submit">Sign in again</button><input type="image" src="${there}/image.png"></form><button formaction="${there}/button">Go on</button><isindex action="${there}/index">`,
    trackers: `<img src="${there}/1.gif" width="1" height="1"><img srcset="${there}/2.png 1x, ${there}/3.png 2x"><picture><source srcset="${there}/4.png"><img src="${there}/5.png"></picture><div style="background:url(${there}/6.png)">b</div><table background="${there}/7.png"><tr><td background="${there}/8.png">t</td></tr></table><style>@import url(${there}/9.css);@font-face{font-family:x;src:url(${there}/10.woff)}p{font-family:x;background-image:image-set("${there}/11.png" 1x)}</style><p>words</p><link rel="stylesheet" href="${there}/12.css"><link rel="preload" as="image" href="${there}/13.png"><link rel="prefetch" href="${there}/14"><link rel="dns-prefetch" href="${there}"><link rel="icon" href="${there}/15.ico"><video poster="${there}/16.png" src="${there}/17.mp4" autoplay></video><audio src="${there}/18.mp3" autoplay></audio><object data="${there}/19"></object><embed src="${there}/20"><input type="image" src="${there}/21.png"><body background="${there}/22.png"><ul style="list-style-image:url(${there}/23.png)"><li>l</li></ul><div style="content:url(${there}/24.png);cursor:url(${there}/25.png),auto;border-image:url(${there}/26.png)">c</div>`,
    svg: `<svg xmlns="http://www.w3.org/2000/svg" onload="${RUN}"><script>${RUN}</script><image href="${there}/s1.png" xlink:href="${there}/s2.png"/><use href="${there}/s3.svg#a"/><a xlink:href="javascript:${RUN}"><text y="20">Look</text></a><foreignObject><iframe src="${there}/s4"></iframe></foreignObject><animate attributeName="href" to="javascript:${RUN}"/><style>@import url(${there}/s5.css)</style></svg><img src="data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg'><image href='${there}/s6.png'/><script>${RUN}</script></svg>">`,
    math: `<math><mtext><table><mglyph><style><!--</style><img title="--&gt;&lt;img src=x onerror=${RUN}&gt;"></table></mtext><maction actiontype="statusline" xlink:href="javascript:${RUN}">m</maction><annotation-xml encoding="text/html"><script>${RUN}</script></annotation-xml></math><math href="javascript:${RUN}"><mi>x</mi></math><svg></p><style><a id="</style><img src=x onerror=${RUN}>">`,
    frames: `<iframe src="${there}/f1"></iframe><iframe srcdoc="<script>${RUN}</script><img src='${there}/f2.png'>"></iframe><frameset><frame src="${there}/f3"></frameset><meta http-equiv="refresh" content="0;url=${there}/f4"><base href="${there}/"><a href="/f5" target="_top">Top</a><portal src="${there}/f6"></portal><noscript><iframe src="${there}/f7"></iframe></noscript><template><img src="${there}/f8.png"></template>`,
    words: `<title></title><plaintext></body></html><script>${RUN}</script><xmp></xmp><textarea></textarea><img src="x" alt="&quot; data-picture=&quot;https://x&quot; onerror=&quot;${RUN}">`,
    link: `<p>Read it at <a id="go" href="${there}/clicked" target="_top" rel="opener">harbor.example</a>.</p>`,
  };
}
const letter = (name: string, html: string) => `From: Harbor <crew@harbor.example>\r\nTo: Sam <sam@tidewater.example>\r\nSubject: About ${name}\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n${html}<p>The end of ${name}</p>\r\n`;

/** With `/at` in place of what the organization is called. */
const where = (url: string) => url.replace(/^(\w+:\/\/[^/]+)\/[^/]+/, '$1/at');
const wrong: string[] = [];
const must = (ok: boolean, why: string) => { if (!ok) { wrong.push(why); console.log(`  no  ${why}`); } };

async function tryIn(kind: BrowserType): Promise<void> {
  const which = kind.name();
  const { there, heard, end } = await sender();
  const folder = mkdtempSync(join(tmpdir(), 'nbk-hostile-'));
  const nbk = spawn(NBK, ['serve', '--listen', '127.0.0.1:0', '--folder', folder, '--person', 'Sam', '--web', fileURLToPath(new URL('../dist', import.meta.url))], { stdio: ['ignore', 'pipe', 'inherit'] });
  const browser = await kind.launch();
  try {
    let invite = '';
    for await (const line of createInterface(nbk.stdout)) {
      invite = /http:\S+\/invite\/\S+/.exec(line)?.[0] ?? '';
      if (invite) break;
    }
    if (!invite) throw new Error('nbk ended before it gave a link');
    const { origin } = new URL(invite);
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);
    await page.goto(invite);
    await page.getByRole('textbox', { name: 'What is it called?' }).fill('Tidewater');
    await page.getByRole('button', { name: 'Continue' }).click();
    await comeIn(page, 'Sam');
    await page.locator('.nb-shell').waitFor();
    // Whatever leaves the browser for anywhere else, also if nobody answers there.
    const left: string[] = [];
    context.on('request', (one) => { if (!one.url().startsWith(origin) && !/^(?:data|blob|about):/.test(one.url())) left.push(one.url()); });
    page.on('dialog', (one) => { left.push(`a dialog: ${one.message()}`); void one.dismiss(); });
    for (const [name, html] of Object.entries(lettersFrom(there))) {
      const made = await page.evaluate(async ([title, text]) => {
        const got = await fetch('/v1/create', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ in: '/', name: `${title}.eml`, text }) });
        return got.ok ? '' : await got.text();
      }, [name, letter(name, html)] as const);
      if (made) throw new Error(made);
      left.length = 0;
      heard.length = 0;
      const address = `${origin}/at/${name}.eml`;
      await page.goto(address);
      const frame = page.frameLocator('iframe[title]').first();
      const shows = await frame.locator('body').getByText(/The end of/).first().waitFor({ state: 'attached' }).then(() => true, () => false);
      must(shows, `${which}: ${name} is not shown at all`);
      // Whatever starts late, such as a page that goes on by itself.
      await page.waitForTimeout(700);
      if (SHOW) await page.screenshot({ path: join(SHOW, `${which} ${name}.png`) });
      const inside = await frame.locator('html').evaluate((root) => ({
        odd: [...root.querySelectorAll('script,iframe,frame,object,embed,form,input,button,svg,math,link,video,audio,portal,template')].map((one) => one.tagName.toLowerCase()),
        on: [...root.querySelectorAll('*')].flatMap((one) => one.getAttributeNames().filter((it) => it.startsWith('on') || it === 'srcset')),
        links: [...root.querySelectorAll('a[href]')].map((one) => (one as HTMLAnchorElement).protocol).filter((it) => !/^(?:https?|mailto|tel):$/.test(it)),
      }));
      must(inside.odd.length + inside.on.length + inside.links.length === 0, `${which}: ${name} still has ${JSON.stringify(inside)}`);
      must(left.length === 0 && heard.length === 0, `${which}: ${name} asked for ${[...left, ...heard].join(', ')}`);
      must(where(page.url()) === address, `${which}: ${name} led to ${page.url()}`);
      const outside = await page.evaluate(() => ({ title: document.title, taken: 'taken' in window }));
      must(!outside.taken && !/taken/.test(outside.title), `${which}: ${name} ran something: ${JSON.stringify(outside)}`);
      // The app around it is still what somebody presses.
      const covered = await page.evaluate(() => {
        const box = document.querySelector('iframe[title]')?.getBoundingClientRect();
        const at = document.elementFromPoint(20, 20);
        return { over: at?.tagName === 'IFRAME', wide: (box?.width ?? 0) > innerWidth, high: box?.height ?? 0 };
      });
      must(!covered.over && !covered.wide && covered.high <= 50_000, `${which}: ${name} covers the app: ${JSON.stringify(covered)}`);
      if (name === 'link') {
        const [opened] = await Promise.all([context.waitForEvent('page'), frame.getByRole('link').first().click()]);
        await opened.waitForLoadState();
        must(heard.some((one) => one.endsWith('/clicked')), `${which}: the link leads nowhere`);
        must(await opened.evaluate(() => window.opener === null && document.referrer === ''), `${which}: the page that opened knows where it came from`);
        await opened.waitForTimeout(300);
        must(where(page.url()) === address, `${which}: the page that opened led the app to ${page.url()}`);
        await opened.close();
      }
      console.log(` ok  ${which}: ${name}`);
    }
  } finally {
    await browser.close();
    end();
    await new Promise((gone) => { nbk.once('exit', gone); nbk.kill(); });
    rmSync(folder, { recursive: true, force: true });
  }
}

await Promise.all([chromium, webkit].map(tryIn));
if (wrong.length > 0) process.exitCode = 1;

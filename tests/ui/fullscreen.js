// Videos in fullscreen.
const { chromium } = require('./browser'); const fs = require('fs');
const B = process.env.BASE, S = __dirname + '/../files', ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, JSON.stringify(x));
(async () => {
  await fetch(B + '/api/create', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"name":"fs"}' });
  const v = await (await fetch(`${B}/api/images?name=clip.mp4`, { method: 'POST', headers: { 'content-type': 'video/mp4' }, body: fs.readFileSync(S + '/clip.mp4') })).json();
  const br = await chromium.launch(); const V = `.item[data-id="${v.id}"] `;
  const p = await (await br.newContext({ viewport: { width: 1000, height: 700 } })).newPage(); p.setDefaultTimeout(6000);
  p.on('pageerror', (e) => ok('no errors', false, e.message));
  await p.goto(B); await p.waitForSelector(V + '.vid'); await p.evaluate(() => moodboard.scriptsReady); await p.waitForTimeout(700);
  const st = () => p.evaluate((s) => { const w = document.querySelector(s + 'video'), i = document.querySelector(s).style; return { fs: !!document.fullscreenElement, paused: w.paused, sel: !!document.querySelector('.item.selected'), focus: document.activeElement.className || document.activeElement.tagName, pos: i.transform + i.left + i.top }; }, V);
  const flips = async (n, f) => { const a = await st(); await f(); await p.waitForTimeout(500); const b = await st(); ok(n, b.fs && a.paused !== b.paused && a.pos === b.pos && !b.sel, [a, b]); };
  await p.hover(V + '.vid'); await p.click(V + '.vid-full'); await p.waitForTimeout(900); let s = await st(); ok('fullscreen, playing', s.fs && !s.paused, s);
  await p.mouse.move(500, 300); await p.waitForTimeout(200); await p.screenshot({ path: process.env.OUT + '/fs1.png' });
  for (const n of [1, 2]) await flips('space ' + n, () => p.keyboard.press('Space'));
  for (const n of [1, 2]) await flips('picture click ' + n, () => p.mouse.click(500, 300));
  for (const n of [1, 2]) await flips('space after click ' + n, () => p.keyboard.press('Space'));
  for (const n of [1, 2]) await flips('play button ' + n, () => p.mouse.click(+process.env.BX || 32, +process.env.BY || 650));
  const z = await p.evaluate(() => JSON.stringify(moodboard.view)); await p.mouse.move(500, 300); await p.mouse.wheel(0, 200); await p.waitForTimeout(300); ok('wheel leaves the board alone', z === await p.evaluate(() => JSON.stringify(moodboard.view)));
  await p.evaluate(() => document.activeElement.blur());
  for (const n of [1, 2]) await flips('space, not focused ' + n, () => p.keyboard.press('Space'));
  await p.screenshot({ path: process.env.OUT + '/fs2.png' });
  await p.evaluate(() => document.exitFullscreen()); await p.waitForTimeout(500); s = await st(); ok('left fullscreen', !s.fs, s);
  ok('no browser controls on the board', !await p.evaluate((s) => document.querySelector(s + 'video').controls, V));
  process.exit(0);
})().catch((e) => { console.log('CRASH', e.stack.slice(0, 500)); process.exit(1); });

// The same board open twice, on a desktop and a phone: playing, undo, retrying and dismissing.
const { chromium } = require('./browser');
const fs = require('fs');
const B = process.env.BASE, S = __dirname + '/../files';
const post = (p, b) => fetch(B + p, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(b) }).then((r) => r.json());
const ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, x);
(async () => {
  await post('/api/create', { name: 'two' + Date.now() });
  const v = await (await fetch(B + '/api/images?name=clip.mp4&x=0&y=0', { method: 'POST', body: fs.readFileSync(S + '/clip.mp4') })).json();
  const br = await chromium.launch();
  const errs = [];
  const open = async (o) => {
    const p = await (await br.newContext(o)).newPage(); p.setDefaultTimeout(8000);
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto(B); await p.waitForSelector('.item.video'); return p;
  };
  const p = await open({ viewport: { width: 1300, height: 850 } }), ph = await open({ viewport: { width: 390, height: 780 }, isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
  const vid = `.item[data-id="${v.id}"]`;
  let it = {}; for (let i = 0; i < 40 && !it.poster; i++) { await p.waitForTimeout(100); it = await (await fetch(`${B}/api/items/${v.id}`)).json(); }
  const r = await post('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'view_images', arguments: {} } });
  ok('MCP sees the still', r.result.content.some((c) => c.type === 'image'), r.result.content.map((c) => c.type).join());
  await p.evaluate(() => moodboard.setLocked(true));
  await p.click(vid + ' .vid-play'); await p.waitForTimeout(500);
  ok('plays while locked', await p.$eval(vid + ' video', (x) => !x.paused));
  await p.evaluate(() => { moodboard.setLocked(false); window.vx = moodboard.view.x; moodboard.view.x -= 5000; moodboard.applyView(); }); await p.waitForTimeout(400);
  ok('stops when scrolled away', await p.evaluate((i) => [...document.querySelectorAll('video'), moodboard.spare.get(i)?.querySelector('video')].filter(Boolean).every((x) => x.paused), v.id));
  await p.evaluate(() => { moodboard.view.x = vx; moodboard.applyView(); });
  await p.evaluate((i) => moodboard.deleteItem(i), v.id); await p.waitForFunction((s) => !document.querySelector(s), vid);
  await p.evaluate(() => document.activeElement.blur()); await p.keyboard.press('Control+z'); await p.waitForSelector(vid);
  const back = await (await fetch(`${B}/api/items/${v.id}`)).json();
  ok('delete + undo keeps the still', back.poster && (await fetch(B + '/files/' + back.poster)).ok, back.poster);
  await post('/api/videos/generate', { prompt: 'FAIL one', x: 0, y: 260 });
  await Promise.all([p, ph].map((q) => q.waitForSelector('.generating.failed', { timeout: 15000 })));
  await p.click('.generating.failed button:has-text("Try again")');
  await ph.waitForFunction(() => document.querySelector('.generating') && !document.querySelector('.generating.failed')); ok('try again restarts it on both', true);
  await ph.waitForSelector('.generating.failed', { timeout: 15000 });
  await p.waitForSelector('.generating.failed'); await p.click('.generating.failed button:has-text("Dismiss")');
  await ph.waitForFunction(() => !document.querySelector('.generating')); ok('dismissed on both', true);
  await ph.evaluate(() => moodboard.setLocked(false)); await ph.click('#add-gen'); await ph.click('#gen-mode-video');
  await ph.waitForSelector('#gen-opts select'); await ph.waitForTimeout(400); await ph.screenshot({ path: process.env.OUT + '/12-phone.png' });
  ok('no errors', !errs.length, errs.join()); await br.close();
})().catch((e) => { console.log('CRASH', e.message.slice(0, 500)); process.exit(1); });

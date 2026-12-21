// Videos on the board and generating them: the form, prices, progress, failures. Desktop and phone.
const { chromium } = require('./browser');
const fs = require('fs');
const B = process.env.BASE, S = __dirname + '/../files';
const post = (p, b) => fetch(B + p, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(b) }).then((r) => r.json());
const ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, x);
const left = (p, sel, dy) => p.$eval(sel, (n, dy) => { const r = n.getBoundingClientRect(); return [r.x + 30, r.y + dy]; }, dy);

(async () => {
  await post('/api/create', { name: 'ui' + Date.now() });
  const up = (n, q) => fetch(`${B}/api/images?name=${n}&${q}`, { method: 'POST', body: fs.readFileSync(`${S}/${n}`) }).then((r) => r.json());
  const a = await up('tall.png', 'x=0&y=0'), b = await up('tall2.png', 'x=340&y=0'), v = await up('clip.mp4', 'x=700&y=0');
  ok('mp4 probed', v.kind === 'video' && v.iw === 640 && v.ih === 360 && Math.abs(v.seconds - 3) < 0.1, v.seconds);
  const br = await chromium.launch();
  const errs = [], sent = [];
  const open = async (o) => {
    const p = await (await br.newContext(o)).newPage();
    p.on('request', (r) => r.url().endsWith('/poster') && sent.push(r.url()));
    p.setDefaultTimeout(8000);
    p.on('pageerror', (e) => errs.push(e.message));
    p.on('console', (m) => m.type() === 'error' && errs.push(m.text()));
    await p.goto(B);
    await p.waitForSelector('.item.video');
    return p;
  };
  const [p, ph] = await Promise.all([
    open({ viewport: { width: 1300, height: 850 } }),
    open({ viewport: { width: 390, height: 780 }, isMobile: true, hasTouch: true, deviceScaleFactor: 2 }),
  ]);
  const shot = (q, n) => q.screenshot({ path: `${process.env.OUT}/${n}.png` });
  const item = async (id) => (await fetch(`${B}/api/items/${id}`)).json();
  let it = {};
  for (let i = 0; i < 40 && !it.poster; i++) { await p.waitForTimeout(100); it = await item(v.id); }
  ok('the server’s poster, none from the page', it.poster?.startsWith('.frames/') && !sent.length, [it.poster, sent]);

  const vid = `.item[data-id="${v.id}"]`, img = `.item[data-id="${a.id}"]`;
  await p.click(vid + ' .vid-play');
  await p.waitForTimeout(700);
  ok('plays', await p.$eval(vid + ' video', (x) => !x.paused && x.currentTime > 0.2));
  await p.hover(vid + ' .vid'); await p.click(vid + ' .vid-toggle');
  ok('pauses', await p.$eval(vid + ' video', (x) => x.paused));
  await p.mouse.click(...await left(p, vid, 40));
  await shot(p, '1-item');

  await p.mouse.click(...await left(p, img, 140));
  await p.click(img + ' [title="Use in a video…"]');
  ok('asks what it is for', (await p.$$eval('.ref-menu .ref-opt', (o) => o.map((x) => x.firstChild.firstChild.textContent).join())) === 'Start frame,End frame,Reference');
  await shot(p, '1b-ask');
  await p.click('.ref-menu .ref-opt >> nth=0');
  await p.waitForSelector('#gen-opts select');
  await p.waitForTimeout(400);
  const price = () => p.textContent('#gen-model .chip-price');
  ok('shape follows frame', await p.evaluate(() => moodboard.gen.aspect) === '9:16');
  ok('length fitted to veo', await p.evaluate(() => moodboard.gen.duration) === 4, await price());
  await shot(p, '2-panel');
  const p1 = await price();
  await p.click('.gen-sound');
  ok('sound changes price', p1 !== await price(), p1 + ' -> ' + await price());
  await p.click('#gen-model');
  await p.waitForTimeout(200);
  await shot(p, '3-menu');
  await p.fill('#gen-search', 'runway');
  await p.keyboard.press('Enter');
  ok('runway fitted', await p.evaluate(() => [moodboard.gen.duration, moodboard.gen.resolution, document.querySelector('.gen-sound').disabled].join()) === '4,720p,true', await price());
  await p.evaluate((i) => moodboard.addRefs([moodboard.refFromItem(moodboard.items.get(i))], 'end'), b.id);
  ok('warns on end frame', /can't end/.test(await p.textContent('.ref-warn')));
  await p.click('#gen-model');
  await p.fill('#gen-search', 'wan');
  await p.keyboard.press('Enter');
  ok('wan takes both', !(await p.textContent('.ref-warn')) && (await p.$$eval('.ref-role', (r) => r.map((x) => x.textContent).join())) === 'Start,End');
  await p.fill('#gen-prompt', 'NEED8 petals falling');
  await p.keyboard.press('Enter');
  await ph.waitForSelector('.generating');
  ok('other page sees the placeholder', true);
  await p.waitForTimeout(2500);
  ok('one placeholder', (await p.$$('.generating')).length === 1, await p.textContent('.generating .g-meta'));
  await shot(p, '4-running');

  await post('/api/videos/generate', { prompt: 'FAIL scary thing', x: 700, y: 400 });
  await p.reload({ waitUntil: 'domcontentloaded', timeout: 30000 });   // (the videos needn't have loaded)
  await p.waitForSelector('.generating');
  ok('survives reload', true);
  await Promise.all([p, ph].map((q) => q.waitForFunction(() => document.querySelectorAll('.item.video').length === 2
    && document.querySelectorAll('.generating').length === 1 && document.querySelector('.generating.failed'), null, { timeout: 15000 })));
  ok('video arrived and failure shown, on both pages', true);
  await p.waitForTimeout(600);
  await Promise.all([shot(p, '5-done'), shot(ph, '6-phone')]);

  await p.click('#gens-btn');
  await p.waitForSelector('.gen-row-item');
  await p.waitForTimeout(400);
  await shot(p, '7-list');
  await p.click('.gen-row-item.live [title="Details"]');
  await p.waitForTimeout(600);
  await shot(p, '8-details');
  await p.click('.gd-modal .gd-regen');
  await p.waitForTimeout(500);
  const again = await p.evaluate(() => [moodboard.gen.mode, moodboard.gen.model, moodboard.gen.refs.map((r) => r.role).join('+'), moodboard.gen.aspect].join());
  ok('again keeps choices', again === 'video,alibaba/wan-3.0,start+end,9:16', again);

  await p.fill('#gen-prompt', 'REFUSE this');
  await p.keyboard.press('Enter');
  await p.waitForFunction(() => document.querySelectorAll('.generating.failed').length === 2);
  ok('refusal shown', true);
  await p.click('#add-gen');
  await p.click('#gen-mode-image');
  await p.waitForTimeout(400);
  ok('image mode back', await p.evaluate(() => moodboard.gen.model === 'google/gemini-3.1-flash-image'
    && document.querySelector('#gen-opts').hidden && !!document.querySelector('.gen-row #gen-aspects')));
  await shot(p, '9-image');
  await p.click('#gen-close');

  await p.setInputFiles('#file-input', S + '/clip.mp4');
  await p.waitForFunction(() => document.querySelectorAll('.item.video').length === 3);
  ok('upload via picker', true);
  const { path } = await (await fetch(B + '/api/board')).json();
  fs.copyFileSync(S + '/clip.mp4', path + '/dropped.mp4');
  await p.waitForFunction(() => document.querySelectorAll('.item.video').length === 4);
  ok('file put in the folder', true);

  await ph.evaluate(() => moodboard.setLocked(false));
  await ph.click('#add-gen');
  await ph.click('#gen-mode-video');
  await ph.waitForSelector('#gen-opts select');
  await ph.waitForTimeout(400);
  await shot(ph, '10-phone-panel');
  const bad = errs.filter((e) => !/status of 502/.test(e));   // (the refusal above)
  ok('no errors', !bad.length, bad.join());
  // Back home, the board is closed: a request on its way at that moment may be
  // refused (here or on the phone), but once home, nothing asks about it.
  const asked = [];
  p.on('request', (r) => /\/api\/(search|board|items)/.test(r.url()) && asked.push([Date.now(), r.url()]));
  await p.click('#back-btn');
  await p.waitForSelector('#home:not([hidden])');
  const home = Date.now();
  await p.waitForTimeout(2500);
  await shot(p, '11-home');
  const late = asked.filter(([t]) => t > home).map(([, u]) => u);
  ok('nothing asks about a closed board', !late.length, late.join());
  await br.close();
})().catch((e) => { console.log('CRASH', e.message); process.exit(1); });

// References and start/end frames for generation, @ in the description, reloading after an update.
const { chromium } = require('./browser');
const fs = require('fs');
const B = process.env.BASE, S = __dirname + '/../files';
const post = (p, b) => fetch(B + p, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(b) }).then((r) => r.json());
const ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, x);
const jobs = () => fs.readFileSync(process.env.OUT + '/../mock.log', 'utf8').trim().split('\n').map((l) => JSON.parse(l));
(async () => {
  await post('/api/create', { name: 'four' + Date.now() });
  const up = (n, q) => fetch(`${B}/api/images?name=${n}&${q}`, { method: 'POST', body: fs.readFileSync(`${S}/${n}`) }).then((r) => r.json());
  const a = await up('tall.png', 'x=0&y=0&caption=hero'), b = await up('tall2.png', 'x=340&y=0'), v = await up('clip.mp4', 'x=700&y=0');
  const c = await up('tall2.png', 'x=1200&y=0');
  const br = await chromium.launch();
  const errs = [];
  const p = await (await br.newContext({ viewport: { width: 1300, height: 850 } })).newPage(); p.setDefaultTimeout(7000);
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto(B); await p.waitForSelector('.item.video');
  const shot = (n) => p.screenshot({ path: `${process.env.OUT}/${n}.png` });
  const roles = () => p.$$eval('.ref-chip .ref-role', (r) => r.map((x) => x.textContent).join());
  const slots = () => p.$$eval('.ref-slot', (r) => r.map((x) => x.textContent + (x.classList.contains('blocked') ? '-' : '')).join());
  const model = async (q) => { await p.click('#gen-model'); await p.fill('#gen-search', q); await p.keyboard.press('Enter'); };
  const val = () => p.$eval('#gen-prompt', (t) => t.value);
  const pick = (n) => p.click(`.ref-pick-cell >> nth=${n}`);

  await p.click('#add-gen'); await p.click('#gen-mode-video'); await p.waitForSelector('.ref-slot');
  await p.waitForFunction(() => moodboard.modelInfo(moodboard.gen.model));
  ok('empty slots', await slots() === 'Start,End,Reference', await slots()); await shot('20-slots');
  // frames
  await p.click('.ref-slot[data-role=end]'); await p.waitForSelector('.ref-pick-cell'); await shot('21-pick-end'); await pick(0);
  ok('end alone warns', /start frame too/.test(await p.textContent('.ref-warn')) && await roles() === 'End');
  ok('references blocked by frames', await slots() === 'Start,Reference-', await slots());
  await p.click('.ref-slot[data-role=start]'); await pick(1);
  ok('both frames', await roles() === 'Start,End');
  const items0 = await p.evaluate(() => [moodboard.withRole('start')[0].item, moodboard.withRole('end')[0].item]);
  await p.click('.ref-chip .ref-role'); await p.waitForTimeout(200); await shot('22-role-menu'); await p.click('.ref-menu .ref-opt >> nth=1');
  const items1 = await p.evaluate(() => [moodboard.withRole('start')[0].item, moodboard.withRole('end')[0].item]);
  ok('swap start and end', items0[0] === items1[1] && items0[1] === items1[0]);
  await p.click('.ref-chip .ref-role'); ok('cannot mix in a reference', await p.$eval('.ref-menu .ref-opt:nth-child(3)', (o) => o.disabled)); await p.keyboard.press('Escape');
  await p.fill('#gen-prompt', ''); await p.click('#gen-prompt'); await p.keyboard.type('@'); await p.waitForSelector('.at-none'); ok('@ with frames explains', /@ is for references/.test(await p.textContent('.at-none'))); await p.keyboard.press('Escape');
  await p.fill('#gen-prompt', 'frames here'); await p.keyboard.press('Enter'); await p.waitForTimeout(700);
  let j = jobs().filter((x) => x.prompt === 'frames here').pop();
  ok('sent as frames', j && j.frame_images.map((f) => f.frame_type).join() === 'first_frame,last_frame' && !j.input_references);

  // @ mentions
  await p.click('#add-gen'); await model('grok');
  await p.fill('#gen-prompt', ''); await p.click('#gen-prompt'); await p.keyboard.type('The man from @'); await p.waitForSelector('.at-cell'); await p.waitForTimeout(300); await shot('23-at');
  ok('@ lists the board', (await p.$$('.at-cell')).length === 3);
  await p.keyboard.type('hero'); await p.waitForFunction(() => document.querySelectorAll('.at-cell').length === 1); ok('@ filters by caption', true);
  await p.keyboard.press('Enter'); ok('@ inserts and attaches', await val() === 'The man from @Image1 ' && await roles() === 'Image 1', await val());
  await p.keyboard.type('rides @'); await p.waitForSelector('.at-cell'); await p.keyboard.press('ArrowRight'); await p.keyboard.press('Enter');
  ok('second one', await val() === 'The man from @Image1 rides @Image2 ', await val());
  await p.keyboard.type('mail x@y and @nothingcalledthis'); await p.waitForTimeout(250); ok('other @ left alone', !(await p.$('.at-menu')));
  ok('Grok: no 1080p with references', await p.$$eval('#gen-opts select:nth-of-type(2) option', (o) => o.map((x) => x.value).join()) === '480p,720p');
  await shot('24-refs');
  await p.keyboard.press('Enter'); await p.waitForTimeout(700);
  j = jobs().filter((x) => /rides/.test(x.prompt)).pop();
  ok('grok naming, sent as references', j && j.prompt.startsWith('The man from <IMAGE_0> rides <IMAGE_1> mail x@y') && j.input_references.length === 2 && !j.frame_images, j && j.prompt);
  // renumbering
  await p.click('#add-gen'); await p.fill('#gen-prompt', ''); await model('veo 3.1 fast');
  await p.evaluate(([x, y]) => moodboard.addRefs([x, y].map((i) => moodboard.refFromItem(moodboard.items.get(i)))), [a.id, b.id]);
  await p.fill('#gen-prompt', 'A @Image1 and @Image2 here');
  ok('Veo: 8 s with references', await p.evaluate(() => moodboard.gen.duration) === 8, await p.textContent('#gen-model .chip-price') + ' | ' + await p.getAttribute('#gen-go', 'title')); await shot('27-price');
  await p.hover('.ref-chip'); await p.click('.ref-chip .ref-x'); ok('removing renumbers', await val() === 'A and @Image1 here', await val());
  await p.keyboard.press('End'); await p.keyboard.type(' @Image4 '); ok('missing one is flagged', /@Image4 isn't attached/.test(await p.textContent('.ref-warn')));
  await p.keyboard.press('Enter'); await p.waitForTimeout(200); ok('and not sent', !(await p.$eval('#gen', (g) => g.hidden)));
  await model('gen-4.5'); ok('Gen-4.5 refuses references', /doesn't take references/.test(await p.textContent('.ref-warn')) && await slots() === 'Start-', await slots());
  // image mode
  await p.click('#gen-mode-image'); await p.waitForFunction(() => moodboard.modelInfo(moodboard.gen.model)); await p.fill('#gen-prompt', 'paint @Image1');
  ok('image mode keeps them, with paperclip', await roles() === 'Image 1' && await p.isVisible('.gen-attach') && !(await p.$('.ref-slot')), await roles());
  await p.click('#gen-mode-video');
  // pasting a file into the description puts it on the board
  await p.evaluate(() => { moodboard.gen.refs = []; moodboard.renderGenControls(); });
  const before = await p.evaluate(() => moodboard.items.size);
  await p.evaluate(async () => {
    const c = document.createElement('canvas'); c.width = c.height = 40; const bl = await new Promise((r) => c.toBlob(r));
    const d = new DataTransfer(); d.items.add(new File([bl], 'x.png', { type: 'image/png' }));
    document.querySelector('#gen-prompt').dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true }));
  });
  await p.waitForFunction((n) => moodboard.items.size === n + 1, before); ok('pasted image goes to the board, not attached', await roles() === '');
  ok('no upload for references', !(await p.$('#gen input[type=file]')));
  const bad = await fetch(B + '/api/videos/generate', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ prompt: 'x', references: [{ url: 'https://example.com/a.png' }] }) });
  ok('server takes board items only', bad.status === 422, bad.status);
  await p.click('#gen-close');
  // generate again keeps roles
  await p.evaluate(async () => { const g = (await moodboard.request('GET', '/api/generations')).generations.find((x) => /rides/.test(x.prompt)); moodboard.openGen(await moodboard.remake(g)); });
  await p.waitForTimeout(300); ok('again: references stay references', await roles() === 'Image 1,Image 2', await roles()); await p.click('#gen-close');
  await fetch(`${B}/api/items/${a.id}`, { method: 'DELETE' });
  await p.evaluate(async () => { const g = (await moodboard.request('GET', '/api/generations')).generations.find((x) => /rides/.test(x.prompt)); moodboard.openGen(await moodboard.remake(g)); });
  await p.waitForTimeout(300); ok('again, with one image gone', await roles() === 'Image 1' && /^The man from rides @Image1 mail/.test(await val()) && /no longer on the board/.test(await p.textContent('#toast')), await val()); await p.click('#gen-close');
  // from the toolbar, as a reference, next to one that's there
  await p.evaluate(() => { moodboard.openGen({ mode: 'video', refs: [] }); }); await p.waitForTimeout(200); await model('wan');
  await p.evaluate((i) => moodboard.addRefs([moodboard.refFromItem(moodboard.items.get(i))]), b.id);
  await p.evaluate((i) => { moodboard.select(i); document.querySelector(`.item[data-id="${i}"] [title="Use in a video…"]`).click(); }, c.id);
  ok('frames not offered next to references', await p.$$eval('.ref-menu .ref-opt', (o) => o.map((x) => +x.disabled).join()) === '1,1,0');
  await p.click('.ref-menu .ref-opt >> nth=2'); await p.waitForTimeout(400); ok('added separately as a reference', await roles() === 'Image 1,Image 2', await roles());
  // app updated while open: waits for the user, then reloads by itself
  let ver = 'new'; 
  await p.evaluate(() => { for (const n of document.querySelectorAll('.generating')) if (!moodboard.isJobNode(n)) n.remove(); window.old = true; document.querySelector('#gen-prompt').value = 'half written'; });
  await p.route('**/api/sync*', async (r) => { try { const res = await r.fetch(); const b = await res.json(); if (ver) b.ui = ver; await r.fulfill({ response: res, json: b }); } catch {} });
  const poke = () => post('/api/texts', { text: 'poke', x: 3000, y: 3000 });
  for (let k = 0; k < 3; k++) { await poke(); await p.waitForTimeout(400); } await p.waitForFunction(() => /was updated/.test(document.querySelector('#toast').textContent)); await p.waitForTimeout(400);
  ok('update waits while the panel is in use', await p.evaluate(() => window.old && document.querySelector('#gen-prompt').value === 'half written'));
  const loaded = p.waitForEvent('load');
  await p.evaluate(() => { moodboard.gen.refs = []; document.querySelector('#gen-prompt').value = ''; });
  for (let k = 0; k < 2; k++) { await poke(); await p.waitForTimeout(300).catch(() => {}); } await loaded; ver = null; await p.waitForSelector('.item.video');
  ok('then reloads by itself', await p.evaluate(() => !window.old));
  await p.waitForTimeout(1500); ok('only once', await p.evaluate(() => performance.now() > 1500));
  // fullscreen
  const vid = `.item[data-id="${v.id}"]`;
  await p.evaluate((i) => { moodboard.setLocked(true); for (const n of document.querySelectorAll('.item.video, .generating')) if (n.dataset.id !== i) n.style.display = 'none'; }, v.id);
  await p.hover(vid + ' .vid'); await p.waitForTimeout(200); await shot('25-video'); await p.click(vid + ' .vid-full'); await p.waitForTimeout(900);
  ok('fullscreen, playing, with controls', await p.$eval(vid + ' video', (x) => document.fullscreenElement === x && !x.paused && x.controls && x.clientWidth === innerWidth)); await shot('26-full');
  await p.evaluate(() => document.exitFullscreen()); await p.waitForTimeout(500);
  ok('back on the board', await p.$eval(vid + ' video', (x) => !document.fullscreenElement && !x.controls && x.clientWidth < 500));
  ok('no errors', !errs.length, errs.join()); process.exit(0);
})().catch((e) => { console.log('CRASH', e.message.slice(0, 600)); process.exit(1); });

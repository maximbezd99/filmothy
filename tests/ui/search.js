// Search in the page: `/` opens it, results in two lists, Enter or a click shows the item
// (on its page; a video at the moment that matched), one row for a thing on several pages.
const { chromium } = require('./browser'); const fs = require('fs'), path = require('path'); const B = process.env.BASE;
const ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, typeof x === 'string' ? x : JSON.stringify(x));
const J = { 'content-type': 'application/json' }, call = async (m, u, b) => (await fetch(B + u, { method: m, headers: J, body: b && JSON.stringify(b) })).json();
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
(async () => {
  await call('POST', '/api/create', { name: 's' });
  await call('POST', '/api/pages', { name: 'Clips' });
  const fox = await call('POST', '/api/texts', { text: 'a red fox asleep in the snow', page: 'Clips', x: 0, y: 0 });
  await call('POST', '/api/texts', { text: 'a quiet harbour at dawn', x: 0, y: 0 });
  await call('POST', `/api/items/${fox.id}/show`, { page: 'Default', x: 0, y: 300 });
  const clip = fs.readFileSync(path.join(__dirname, '../files/shots.mp4'));
  const video = await (await fetch(B + '/api/images?name=shots.mp4&page=Clips&x=600&y=0', { method: 'POST', body: clip })).json();
  for (let i = 0; i < 200; i++) { const s = await call('GET', '/api/search'); if (s.items === 4 && s.searchable === 4 && !s.to_go) break; await wait(50); }
  ok('the board is searchable', (await call('GET', '/api/search')).searchable === 4);

  const br = await chromium.launch(); const c = await br.newContext({ viewport: { width: 1300, height: 800 } }); const errs = [];
  const p = await c.newPage(); p.setDefaultTimeout(6000); p.on('pageerror', (e) => errs.push(e.message));
  await p.goto(B); await p.evaluate(() => moodboard.scriptsReady); await p.waitForFunction(() => moodboard.items.size === 2);
  const rows = () => p.evaluate(() => [...document.querySelectorAll('#search-list .search-head, #search-list .search-row')].map((r) => r.classList.contains('search-head') ? '# ' + r.textContent : r.querySelector('.search-where').textContent + (r.classList.contains('picked') ? ' *' : '')));

  await p.keyboard.press('/');
  ok('/ opens it, ready to type', await p.evaluate(() => !moodboard.search.box.hidden && document.activeElement === moodboard.search.input));
  await p.keyboard.type('fox in the snow');
  await p.waitForSelector('.search-row');
  let r = await rows();
  ok('pictures and texts, each under its own heading', r[0] === '# Images and videos' && r.includes('# Texts'), r);
  const cols = await p.evaluate(() => [...document.querySelectorAll('.search-col')].map((c) => Math.round(c.getBoundingClientRect().left)));
  ok('side by side: pictures left, texts right', cols.length === 2 && cols[1] > cols[0] + 300, cols);
  ok('a thing on two pages is one row, with both', r.filter((x) => /^Text/.test(x)).length === 2 && r.some((x) => /^Text · (Default, Clips|Clips, Default)/.test(x)), r);
  await p.screenshot({ path: process.env.OUT + '/1-results.png' });

  // The fox, from the Texts list: there's one here on Default, so it stays.
  const foxAt = await p.evaluate((id) => moodboard.search.results.findIndex((h) => moodboard.all.get(h.id)?.text?.includes('fox')), fox.id);
  for (let i = 0; i < foxAt; i++) await p.keyboard.press('ArrowDown');
  const picked = await p.evaluate(() => [moodboard.search.at, +document.querySelector('.search-row.picked')?.dataset.at]);
  ok('arrow keys pick', picked[0] === foxAt && picked[1] === foxAt, [picked, foxAt]);
  await p.keyboard.press('Enter'); await p.waitForTimeout(500);
  const here = await p.evaluate(() => [moodboard.pageName(moodboard.currentPage), moodboard.items.get(moodboard.selectedId)?.text]);
  ok('Enter: the one on this page, no page change', here[0] === 'Default' && /fox/.test(here[1]), here);

  // The video: on the other page, at the moment that matched.
  const v = await p.evaluate((id) => moodboard.search.results.findIndex((h) => h.id === id), video.id);
  const hit = await p.evaluate((i) => moodboard.search.results[i], v);
  await p.click(`.search-row[data-at="${v}"]`);
  await p.waitForFunction((id) => moodboard.selectedId === id, video.id);
  await p.waitForFunction((at) => Math.abs((moodboard.nodes.get(moodboard.selectedId)?.querySelector('video')?.currentTime ?? -1) - at) < 0.05, hit.at);
  ok('a video: its page, then the moment', await p.evaluate(() => moodboard.pageName(moodboard.currentPage)) === 'Clips', hit);
  await p.waitForTimeout(400);   // (the view moves there for a moment)
  const bx = await p.evaluate((id) => { const r = moodboard.nodes.get(id).getBoundingClientRect(), s = moodboard.search.box.getBoundingClientRect(); return [r.right <= s.left + 1, Math.round(r.left), Math.round(s.left)]; }, video.id);
  ok('shown beside the panel, not under it', bx[0], bx);
  await p.screenshot({ path: process.env.OUT + '/2-video.png' });

  await p.focus('#search-input'); await p.keyboard.press('Escape');
  ok('Esc in the field closes it', await p.evaluate(() => moodboard.search.box.hidden));
  await p.keyboard.press('Control+f');
  ok('Ctrl+F opens this search, not the browser’s', await p.evaluate(() => !moodboard.search.box.hidden && document.activeElement === moodboard.search.input));
  await p.keyboard.press('Escape');
  // While new things are made searchable: a ring around the button, then none.
  await call('POST', '/api/texts', { text: 'SLOW: an owl at night', x: 0, y: 600 });
  await p.waitForFunction(() => moodboard.$('#search-btn').classList.contains('indexing'), null, { timeout: 4000 });
  const shown = await p.evaluate(() => [getComputedStyle(moodboard.$('.search-ring')).opacity, moodboard.$('#search-btn').title]);
  ok('a ring while it gets ready', /Getting the board ready to search: 0 of 1/.test(shown[1]), shown);
  await p.screenshot({ path: process.env.OUT + '/3-ring.png', clip: { x: 1100, y: 0, width: 200, height: 80 } });
  await p.waitForFunction(() => !moodboard.$('#search-btn').classList.contains('indexing'), null, { timeout: 8000 });
  ok('gone when it’s done', await p.evaluate(() => moodboard.$('#search-btn').title) === 'Search (⌘F)');
  ok('no errors', !errs.length, errs);
  await br.close();
})().catch((e) => { console.log('CRASH', e.stack); process.exit(1); });

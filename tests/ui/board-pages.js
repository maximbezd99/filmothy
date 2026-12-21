// The same item on several pages of a board, in the page, over MCP and over the API.
const { chromium } = require('./browser'); const fs = require('fs');
const B = process.env.BASE, S = __dirname + '/../files', ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, c && !x ? '' : typeof x === 'string' ? x : JSON.stringify(x));
const J = { 'content-type': 'application/json' };
const call = async (m, u, b) => { const r = await fetch(B + u, { method: m, headers: J, body: b && JSON.stringify(b) }); return { st: r.status, ...(await r.json()) }; };
let n = 0; const mcp = async (name, args = {}) => { const r = await (await fetch(B + '/mcp', { method: 'POST', headers: { ...J, accept: 'application/json, text/event-stream' }, body: JSON.stringify({ jsonrpc: '2.0', id: ++n, method: 'tools/call', params: { name, arguments: args } }) })).json(); const t = r.result?.content?.[0]?.text ?? JSON.stringify(r); try { return JSON.parse(t); } catch { return t; } };
const up = async (f, t, page) => (await fetch(`${B}/api/images?name=${f}&page=${page}`, { method: 'POST', headers: { 'content-type': t }, body: fs.readFileSync(S + '/' + f) })).json();
(async () => {
  await call('POST', '/api/create', { name: 'six' });
  const p2 = await call('POST', '/api/pages', { name: 'Moods' }), p3 = await call('POST', '/api/pages', { name: 'Film' });
  const a = await up('tall.png', 'image/png', 'Default'), v = await up('clip.mp4', 'video/mp4', 'Default');
  ok('setup', a.id && v.id, a.id ? '' : a);
  const br = await chromium.launch(); const c = await br.newContext({ viewport: { width: 1200, height: 800 } });
  const p = await c.newPage(); p.setDefaultTimeout(7000); const errs = []; p.on('pageerror', (e) => errs.push(e.message));
  await p.goto(B); await p.waitForSelector(`.item[data-id="${a.id}"]`); await p.evaluate(() => moodboard.scriptsReady); await p.waitForTimeout(500);
  const menu = async (id) => { await p.evaluate((i) => { moodboard.lbClose(); moodboard.select(i); document.querySelector(`.item[data-id="${i}"] .pg-move-btn`).click(); }, id); await p.waitForSelector('.pg-menu'); };
  const board = () => call('GET', '/api/board'); const files = () => fs.readdirSync(process.env.LIBRARY + '/six/images').length;
  const txt = await call('POST', '/api/texts', { text: 'a note about light', page: 'Default' });
  const go = (id) => p.evaluate((x) => moodboard.showPage(x), id);
  const goneMenu = async (id) => { await menu(id); const t = (await p.textContent('.pg-menu')); await p.evaluate(() => moodboard.lbClose()); return t; };
  ok('move menu is only that', await goneMenu(a.id) === 'Move to pageMoodsFilm');
  await go(p2.id); await p.waitForTimeout(500); await p.click('#add-ref'); await p.waitForSelector('.ref-pick-cell'); await p.waitForTimeout(400);
  ok('offers everything', (await p.$$('.ref-pick-cell')).length === 3);
  for (let k = 0; k < 3; k++) await p.click(`.ref-pick-cell >> nth=${k}`); await p.screenshot({ path: process.env.OUT + '/40-pick.png' });
  await p.click('.ref-foot .dark'); await p.waitForFunction(() => moodboard.items.size === 3); await p.waitForTimeout(400); await p.screenshot({ path: process.env.OUT + '/41-added.png' });
  let b = await board(); const a2 = b.items.find((i) => i.page === p2.id && i.file === a.file), v2 = b.items.find((i) => i.page === p2.id && i.file === v.file);
  ok('on this page too, one file', a2 && v2 && files() === 1);
  await p.click('.undo-btn >> nth=0'); await p.waitForFunction(() => moodboard.items.size === 0); await p.click('.undo-btn >> nth=1'); await p.waitForFunction(() => moodboard.items.size === 3); ok('undo and redo as one', true);
  await p.evaluate((i) => moodboard.deleteItem(i), v2.id); await p.waitForFunction(() => moodboard.items.size === 2);
  await p.evaluate((i) => moodboard.deleteItem(i), b.items.find((i) => i.page === p2.id && i.kind === 'text').id); await p.waitForFunction(() => moodboard.items.size === 1);
  await p.click('#add-ref'); await p.waitForSelector('.ref-pick-here'); ok('already here: not offered', (await p.$$('.ref-pick-cell:disabled')).length === 1); await p.keyboard.press('Escape');
  await p.setViewportSize({ width: 390, height: 780 }); await p.waitForTimeout(300); await p.screenshot({ path: process.env.OUT + '/42-phone.png' });
  // (the add bar: a column on the right, or a row at the bottom on phones and in short windows; either way inside the window and clear of the rest)
  const bad = [];
  for (const [w, h] of [[360, 780], [390, 844], [600, 780], [641, 780], [700, 700], [700, 701], [1280, 701], [870, 640], [960, 700], [1280, 800], [1440, 900], [1920, 1080], [1300, 560], [844, 390]]) {
    await p.setViewportSize({ width: w, height: h }); await p.waitForTimeout(80);
    const hit = await p.evaluate(() => {
      // (the add bar, and lock, undo and redo under it where they aren't in the zoom bar)
      const box = (q) => { const b = moodboard.$(q)?.getBoundingClientRect(); return b && b.width ? b : null; };
      const hit = [];
      for (const q of ['#dock', '#edits']) {
        const a = box(q); if (!a) continue;
        const over = (b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
        if (a.left < 0 || a.top < 0 || a.right > innerWidth || a.bottom > innerHeight) hit.push(q + ' outside');
        for (const o of ['.float.zoom', '.corner', '.topbar', '#dock']) if (o !== q && box(o) && over(box(o))) hit.push(q + ' over ' + o);
      }
      const three = ['#lock-btn', '.undo-btn'].every((q) => moodboard.$(q)?.getBoundingClientRect().width > 0);
      if (!three) hit.push('lock or undo not shown');
      return hit.join(', ');
    });
    if (hit) bad.push(`${w}x${h}: ${hit}`);
  }
  ok('the add bar (and lock, undo, redo) in the window, clear of the zoom, the corner buttons, the board name and each other', !bad.length, bad.join('; '));
  await p.setViewportSize({ width: 1200, height: 800 });
  await go('default'); await p.waitForTimeout(500); ok('moves only where it is not', await goneMenu(a.id) === 'Move to pageMoodsHas a referenceFilm');
  await call('DELETE', '/api/items/' + txt.id);
  // shared edit, live on the open page
  const m = await mcp('update_item', { id: a2.id, caption: 'shared cap', x: 700, tags: ['t1'], priority: 'disabled' });
  ok('MCP: says where else', m.also_on?.[0]?.page === 'Default' && m.also_on[0].id === a.id, m);
  await p.waitForSelector(`.item[data-id="${a.id}"].lb-disabled`); ok('change from the other page is seen live', await p.evaluate((i) => moodboard.items.get(i).caption === 'shared cap' && moodboard.items.get(i).x !== 700 && moodboard.items.get(i).tags.length === 1, a.id));
  await p.evaluate((i) => moodboard.changeItem(i, 'Enable', { priority: 'default' }), a.id); await p.waitForTimeout(300); ok('and back', ((await call('GET', '/api/items/' + a2.id)).priority || 'default') === 'default');
  // pickers: once
  await p.evaluate(() => moodboard.openGen({ mode: 'image' })); await p.waitForFunction(() => moodboard.modelInfo(moodboard.gen.model)); await p.click('#gen-prompt'); await p.keyboard.type('@'); await p.waitForSelector('.at-cell'); ok('@ lists it once', (await p.$$('.at-cell')).length === 1); await p.click('.at-cell');
  await p.evaluate((x) => moodboard.addRefs([moodboard.refFromItem(x)]), b.items.find((i) => i.id === a2.id)); ok('attached once', await p.evaluate(() => moodboard.gen.refs.length === 1));
  await p.evaluate(() => { moodboard.gen.refs = []; moodboard.$('#gen-prompt').value = ''; }); await p.click('#gen-close');
  // go to it
  await go(p2.id); await p.waitForSelector(`.item[data-id="${a2.id}"]`);
  const tool = `.item[data-id="${a2.id}"] .pg-move-btn`;
  await p.evaluate((i) => moodboard.select(i), a2.id); ok('reference: show original', /^Show original \(on “Default”\)/.test(await p.getAttribute(tool, 'title')));
  await p.hover(tool); await p.waitForTimeout(400); ok('no move menu on a reference', !(await p.$('.pg-menu'))); await p.screenshot({ path: process.env.OUT + '/43-ref.png' });
  await mcp('update_item', { id: a.id, page: 'Film' }); await p.waitForFunction((t) => /Film/.test(document.querySelector(t).title), tool); ok('original moved: the reference follows, live', await p.evaluate((i) => { const im = document.querySelector(`.item[data-id="${i}"] img`); return im.naturalWidth > 0; }, a2.id));
  await p.click(tool); await p.waitForFunction((i) => moodboard.selectedId === i, a.id); ok('goes to it on its new page', await p.evaluate((f) => moodboard.currentPage === f, p3.id));
  ok('MCP: original', (await mcp('get_item', { id: a2.id })).original?.page === 'Film'); ok('MCP: a reference is not moved', /can't be moved/.test(JSON.stringify(await mcp('update_item', { id: a2.id, page: 'Default' }))));
  await mcp('update_item', { id: a.id, page: 'Default' });
  await go(p2.id); await p.waitForSelector(`.item[data-id="${a2.id}"]`); await p.waitForTimeout(300);
  // remove there, undo
  await p.evaluate((i) => moodboard.deleteItem(i), a2.id); await p.waitForFunction(() => /Still on “Default”/.test(moodboard.$('#toast').textContent)); ok('removed here only', files() === 1 && (await board()).items.length === 2);
  await p.click('.undo-btn >> nth=0'); await p.waitForSelector(`.item[data-id="${a2.id}"]`); ok('undo puts it back', (await board()).items.length === 3);
  await p.evaluate(() => moodboard.showPage('default')); await p.waitForSelector(`.item[data-id="${a.id}"]`);
  await p.waitForTimeout(700);
  // API
  ok('API: again on the same page', (await call('POST', `/api/items/${a.id}/show`, { page: 'Moods' })).st === 400); ok('API: unknown page', (await call('POST', `/api/items/${a.id}/show`, { page: 'x' })).st === 400);
  const s3 = await call('POST', `/api/items/${a.id}/show`, { page: 'Film', x: 10, y: 20, w: 99 }); ok('API: with a place', s3.x === 10 && s3.w === 99 && s3.also_on.length === 2);
  // MCP
  ok('MCP: show_on_page', (await mcp('show_on_page', { id: v.id, page: 'Film' })).page === 'Film'); ok('MCP: needs a page', /missing `page`/.test(JSON.stringify(await mcp('show_on_page', { id: v.id }))));
  ok('MCP: get_page', (await mcp('get_page', { page: 'Film' })).items.length === 2);
  const d = await mcp('delete_item', { id: s3.id }); ok('MCP: still_on', d.still_on?.join() === 'Default,Moods', d);
  const im = await mcp('list_image_models', { references: true }); ok('MCP: image models', Array.isArray(im) && im.length && im.every((x) => x.max_references), im[0]);
  const vm = await mcp('list_video_models'); ok('MCP: video limits', vm.find((x) => /grok/.test(x.id))?.reference_resolutions.join() === '480p,720p');
  ok('MCP: dismiss unknown', /no such generation/.test(JSON.stringify(await mcp('dismiss_generation', { id: 'x' }))));
  const doc = await call('GET', '/openapi.json'); ok('API docs', doc.paths['/api/items/{id}/show'] && JSON.stringify(doc.components.schemas).includes('also_on'));
  ok('counted once', (await (await fetch(B + '/api/boards')).json())[0].count === 2);
  ok('no errors', !errs.length, errs.join()); process.exit(0);
})().catch((e) => { console.log('CRASH', e.stack.slice(0, 700)); process.exit(1); });

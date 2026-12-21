// Working on a timeline's tracks by hand, as an editor would: clips that sit end to end are
// moved and trimmed without cutting into each other, and put back exactly; several edits in
// a row are undone and redone one by one.
const { chromium } = require('./browser'); const fs = require('fs');
const B = process.env.BASE, S = __dirname + '/../files', ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, typeof x === 'string' ? x : JSON.stringify(x));
const api = async (method, url, body) => {
  const r = await fetch(B + url, { method, headers: body && !Buffer.isBuffer(body) ? { 'content-type': 'application/json' } : {}, body: body && !Buffer.isBuffer(body) ? JSON.stringify(body) : body });
  return r.headers.get('content-type')?.includes('json') ? r.json() : Buffer.from(await r.arrayBuffer());
};
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
// Each track's clips as [start, end], to compare.
const layout = (tl) => tl.tracks.map((t) => t.clips.map((c) => [+c.start.toFixed(3), +(c.start + c.duration).toFixed(3)]));
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

(async () => {
  await api('POST', '/api/create', { name: 'tracks' });
  const v = await api('POST', '/api/images?name=clip.mp4&x=1300&y=0', fs.readFileSync(S + '/clip.mp4'));
  const pic = await api('POST', '/api/images?name=still.jpg&x=1300&y=300', fs.readFileSync(S + '/still.jpg'));
  for (let i = 0; i < 100 && !(await api('GET', '/api/items/' + v.id)).seconds; i++) await wait(100);
  // Three clips end to end on V1: the video (3 s), the picture (2 s), the video again.
  const tl = await api('POST', '/api/timelines', { name: 'Cut', size: '640x360', fps: 25, x: 0, y: 0, ops: [
    { op: 'add_clip', item: v.id, track: 'V1' }, { op: 'add_clip', item: pic.id, track: 'V1', duration: 2 }, { op: 'add_clip', item: v.id, track: 'V1' }] });
  const get = async () => (await api('GET', '/api/timelines/' + tl.id)).timeline;
  const T = `.item[data-id="${tl.id}"] `;
  const first = layout(await get());

  const br = await chromium.launch(), errs = [];
  const p = await (await br.newContext({ viewport: { width: 1400, height: 900 } })).newPage(); p.setDefaultTimeout(8000);
  p.on('pageerror', (e) => errs.push(e.message + ' @ ' + (e.stack || '').split('\n').slice(1, 4).join(' | ')));
  await p.goto(B); await p.evaluate(() => moodboard.scriptsReady); await p.waitForSelector(T + '.tl-clip');
  await p.evaluate((id) => moodboard.focusItem(id), tl.id); await p.waitForTimeout(1000);
  const clips = async () => p.$$eval(T + '.tl-clip', (ns) => ns.map((n) => { const r = n.getBoundingClientRect(); return { id: n.dataset.clip, x: r.x, y: r.y, w: r.width, h: r.height }; }));
  const settle = () => p.waitForTimeout(700);   // (the edit made, and the timeline drawn again)
  const dragBy = async (x, y, dx, dy = 0) => { await p.mouse.move(x, y); await p.mouse.down(); for (let i = 1; i <= 8; i++) await p.mouse.move(x + dx * i / 8, y + dy * i / 8); await p.mouse.up(); await settle(); };

  // 1. The middle clip nudged right, into its neighbour, then back: nothing is cut, everything is as it was.
  let [, mid] = await clips();
  await dragBy(mid.x + mid.w / 2, mid.y + mid.h / 2, 25);
  let now = layout(await get());
  ok('moved into its neighbour: the neighbour isn\'t cut', now[0].length === 3 && same(now[0][2], first[0][2]) && same(now[0][1], first[0][1]), [first[0], now[0]]);
  [, mid] = await clips();
  await dragBy(mid.x + mid.w / 2, mid.y + mid.h / 2, -25);
  now = layout(await get());
  ok('and back: just as it was', same(now, first), [first[0], now[0]]);
  // 2. Trimming its end outward stops at the next clip.
  [, mid] = await clips();
  await dragBy(mid.x + mid.w - 2, mid.y + mid.h / 2, 60);
  now = layout(await get());
  ok('trimmed outward: stops at the next clip, which isn\'t cut', same(now, first), [first[0], now[0]]);

  // 3. Several edits in a row, then undone one by one, and redone.
  const states = [layout(await get())];
  let [a] = await clips();
  await dragBy(a.x + a.w - 2, a.y + a.h / 2, -40); states.push(layout(await get()));          // trim the first clip's end
  [a] = await clips();
  await dragBy(a.x + a.w / 2, a.y + a.h / 2, 20); states.push(layout(await get()));           // move it later
  [, mid] = await clips();
  await dragBy(mid.x + 2, mid.y + mid.h / 2, -15); states.push(layout(await get()));          // trim the picture's start earlier
  ok('three edits made', new Set(states.map((s) => JSON.stringify(s))).size === 4, states.map((s) => s[0]));
  await p.mouse.click(5, 880);   // (the board, not the tracks: ⌘Z is the board's undo)
  const undo = async () => { await p.keyboard.press('Control+z'); await settle(); return layout(await get()); };
  const redo = async () => { await p.keyboard.press('Control+Shift+z'); await settle(); return layout(await get()); };
  const back = [await undo(), await undo(), await undo()];
  ok('undone one by one, each back to the state before it', same(back, [states[2], states[1], states[0]]), { want: [states[2][0], states[1][0], states[0][0]], got: back.map((s) => s[0]) });
  const fwd = [await redo(), await redo(), await redo()];
  ok('and redone one by one', same(fwd, [states[1], states[2], states[3]]), { want: [states[1][0], states[2][0], states[3][0]], got: fwd.map((s) => s[0]) });

  // 4. Quick edits, one right after another, then undone as quickly: each step back is right.
  const before4 = layout(await get());
  for (let i = 0; i < 3; i++) { [a] = await clips(); await dragBy(a.x + a.w - 2, a.y + a.h / 2, -12); }
  await p.mouse.click(5, 880);
  for (let i = 0; i < 3; i++) await p.keyboard.press('Control+z');
  await p.waitForTimeout(1500);
  ok('three quick trims, three quick undos: as before', same(layout(await get()), before4), [before4[0], layout(await get())[0]]);

  // 5. A board item dragged over a clip: a ghost at that clip's nearer edge, marked as an insert;
  //    dropped, later clips move along by its length, none is cut.
  await p.evaluate(() => { Object.assign(moodboard.view, { x: 20, y: 20, s: 0.8 }); moodboard.applyView(); }); await p.waitForTimeout(800);
  const t5 = await get(), c0 = t5.tracks[0].clips;
  const lane = await p.locator(T + '.tl-lane').first().boundingBox();
  const px = await p.evaluate((id) => { const n = document.querySelector(`.item[data-id="${id}"] .tl-scroll`); return n.getBoundingClientRect().left; }, tl.id);
  const k = await p.evaluate((sel) => { const c = document.querySelector(sel + '.tl')._ctl; return (c.panel.clientWidth - 148) * c.zoom / Math.max(10, c.it.timeline.duration * 1.15 + 1) * c.panel.getBoundingClientRect().width / c.panel.offsetWidth; }, T);
  const xAt = (t) => px + t * k;
  const from = await p.evaluate((id) => { const r = moodboard.nodes.get(id).getBoundingClientRect(); return [r.x + 20, r.y + 20]; }, pic.id);
  const to = [xAt(c0[0].start + c0[0].duration * 0.3), lane.y + lane.height / 2];
  await p.mouse.move(...from); await p.mouse.down();
  for (let i = 1; i <= 15; i++) await p.mouse.move(from[0] + (to[0] - from[0]) * i / 15, from[1] + (to[1] - from[1]) * i / 15);
  await p.waitForTimeout(200);
  const ghost = await p.evaluate((sel) => { const g = document.querySelector(sel + '.tl-ghost'); return g && { insert: g.classList.contains('insert'), text: g.textContent, left: parseFloat(g.style.left), shown: getComputedStyle(g).borderStyle }; }, T);
  const k0 = await p.evaluate((sel) => { const c = document.querySelector(sel + '.tl')._ctl; return (c.panel.clientWidth - 148) * c.zoom / Math.max(10, c.it.timeline.duration * 1.15 + 1); }, T);
  ok('over a clip: a ghost at its start, saying it\'s an insert', ghost && ghost.insert && /Insert/.test(ghost.text) && Math.abs(ghost.left - c0[0].start * k0) < 2 && ghost.shown !== 'none', [ghost, c0[0].start * k0]);
  await p.screenshot({ path: process.env.OUT + '/ghost.png' });
  await p.mouse.up(); await settle();
  const t5b = await get(), c1 = t5b.tracks[0].clips;
  const shift = c1.find((c) => c.item === pic.id && Math.abs(c.start - c0[0].start) < 0.01)?.duration;
  ok('dropped: put in where that clip began, the rest moved along by its length, none cut', shift > 0 && c1.length === c0.length + 1 && c0.every((c) => c1.some((x) => Math.abs(x.start - c.start - shift) < 0.01 && Math.abs(x.duration - c.duration) < 0.01)), [layout(t5), layout(t5b)]);
  await p.mouse.click(5, 880); await p.keyboard.press('Control+z'); await settle();
  ok('undone', same(layout(await get()), layout(t5)));

  // 6. A track's "+": the page's things, found by name; the one picked goes in at the playhead, then the next after it.
  const end0 = Math.max(...(await get()).tracks[0].clips.map((c) => c.start + c.duration));
  await p.evaluate(([sel, t]) => document.querySelector(sel + '.tl')._ctl.player.seek(t), [T, end0]);
  const v1 = (await get()).tracks[0], plus = `${T}.tl-head[data-track="${v1.id}"] .tl-plus`;
  await p.locator(plus).click(); await p.waitForTimeout(200);
  const rows = await p.$$eval('.tl-pick-row', (ns) => ns.map((n) => n.textContent));
  ok('a track\'s +: what on the page can go on it', rows.length === 2 && rows.some((r) => /clip/.test(r)) && rows.some((r) => /still/.test(r)), rows);
  const says = await p.locator('.tl-pick-where').textContent(), out = await p.locator(`${T}.tl-lane[data-track="${v1.id}"] .tl-ghost`).count();
  ok('it says where, and outlines it on the track', says.includes(v1.name) && /playhead/.test(says) && out === 1, [says, out]);
  await p.screenshot({ path: process.env.OUT + '/picker.png' });
  await p.keyboard.type('still'); await p.keyboard.press('Enter'); await settle();
  await p.locator(plus).click(); await p.keyboard.type('clip'); await p.keyboard.press('Enter'); await settle();
  const t6 = (await get()).tracks[0].clips.filter((c) => c.start >= end0 - 0.01).sort((x, y) => x.start - y.start);
  ok('picked twice: one after the other, from the playhead', t6.length === 2 && Math.abs(t6[0].start - end0) < 0.05 && t6[0].item === pic.id && Math.abs(t6[1].start - (t6[0].start + t6[0].duration)) < 0.05 && t6[1].item === v.id, t6.map((c) => [c.item, c.start, c.duration]));

  // 7. Empty tracks say how to fill them.
  const hint = await p.locator(T + '.tl-lane.tl-audio .tl-hint').textContent().catch(() => '');
  ok('an empty track says how to put things on it', /Drag a sound/.test(hint), hint);

  // 8. Play only this track: in ⋯, in words; it says so on the track; the others are dimmed; once more, off.
  await p.locator(`${T}.tl-head[data-track="${(await get()).tracks[0].id}"] .tl-tog`).last().click();
  const words = await p.$$eval('.tl-menu-item', (ns) => ns.map((n) => n.textContent));
  ok('the track menu says what it does', words.some((w) => /^Play only this track/.test(w)), words);
  await p.locator('.tl-menu-item', { hasText: 'Play only this track' }).click(); await settle();
  const solo = await p.evaluate((sel) => ({ only: document.querySelectorAll(sel + '.tl-only').length, dim: [...document.querySelectorAll(sel + '.tl-head')].map((h) => h.classList.contains('off')) }), T);
  ok('it says "only" on that track, and the others are dimmed', solo.only === 1 && !solo.dim[0] && solo.dim.slice(1).every(Boolean), solo);
  await p.locator(T + '.tl-only').click(); await settle();
  ok('clicked: all play again', (await get()).tracks.every((t) => !t.solo) && await p.locator(T + '.tl-only').count() === 0);

  // 9. A video of another shape than the frame: the two fits in words, the one in use ticked.
  const vc = (await get()).tracks[0].clips.find((c) => c.item === v.id);
  const vbox = await p.locator(`${T}.tl-clip[data-clip="${vc.id}"]`).boundingBox();
  const shape = await p.evaluate((id) => { const it = moodboard.all.get(id); return it.iw / it.ih; }, v.id);
  await p.mouse.click(vbox.x + vbox.width / 2, vbox.y + vbox.height / 2, { button: 'right' }); await p.waitForTimeout(200);
  const fit = await p.$$eval('.tl-menu-item.choice', (ns) => ns.map((n) => [n.querySelector('.tl-menu-label').textContent, n.getAttribute('aria-checked')]));
  await p.screenshot({ path: process.env.OUT + '/clip-menu.png' });
  if (Math.abs(shape / (640 / 360) - 1) < 0.01) ok('same shape as the frame: no fit to choose', fit.length === 0, fit);
  else {
    ok('the fits in words, the one in use ticked', same(fit, [['Whole picture', 'true'], ['Fill the frame', 'false']]), fit);
    await p.locator('.tl-menu-item', { hasText: 'Fill the frame' }).click(); await settle();
    ok('fill chosen', (await get()).tracks[0].clips.find((c) => c.id === vc.id).fit === 'cover');
  }

  // 10. Hide and mute are icons that show their state.
  const head = `${T}.tl-head[data-track="${(await get()).tracks[0].id}"] `;
  await p.locator(head + '.tl-hidden').click(); await settle();
  ok('hidden: the eye is crossed out', (await get()).tracks[0].hidden === true && await p.locator(head + '.tl-hidden.off').count() === 1);
  await p.locator(head + '.tl-hidden').click(); await settle();

  await p.screenshot({ path: process.env.OUT + '/tracks.png' });
  ok('no errors', errs.length === 0, errs);
  process.exit(0);
})().catch((e) => { console.log('CRASH', e.stack.slice(0, 600)); process.exit(1); });

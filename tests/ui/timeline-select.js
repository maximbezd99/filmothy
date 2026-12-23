// Working on several clips at once, and an edit whose answer is lost.
const { api, errors, ok, run, shot } = require('./browser'), { open, focus, timeline } = require('./timeline-kit');
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const near = (a, b) => Math.abs(a - b) < 1e-4;

run(async () => {
  await api('POST', '/api/create', { name: 'select' });
  const words = await api('POST', '/api/texts', { text: 'Words', x: 1500, y: 100 });
  // V1: a 0–2, b 2–4, c 5–7, d 8–10; V2: e 1–3, f 6–8 (25 fps)
  const put = (track, start, duration) => ({ op: 'add_clip', item: words.id, track, start, duration });
  const tl = await api('POST', '/api/timelines', { name: 'Cut', size: '640x360', fps: 25, x: 0, y: 0, ops: [
    { op: 'add_track', kind: 'video', name: 'V2', at: 1 },
    put('V1', 0, 2), put('V1', 2, 2), put('V1', 5, 2), put('V1', 8, 2), put('V2', 1, 2), put('V2', 6, 2)] });
  const get = async () => (await api('GET', '/api/timelines/' + tl.id)).timeline;
  const t0 = await get();
  const [a, b, c, d] = t0.tracks[0].clips.map((x) => x.id), [e, f] = t0.tracks[1].clips.map((x) => x.id);
  const name = { [a]: 'a', [b]: 'b', [c]: 'c', [d]: 'd', [e]: 'e', [f]: 'f' };
  // { a: [track, start, end] }
  const places = (t) => Object.fromEntries(t.tracks.flatMap((k) => k.clips.map((x) =>
    [name[x.id] || x.id, [k.name, +x.start.toFixed(3), +(x.start + x.duration).toFixed(3)]])));
  // Some edits here are refused, and some answers never arrive.
  const p = await open({ width: 1400, ignore: /Failed to load resource/ }), H = timeline(p, tl.id), T = H.sel;
  const sent = [];
  p.on('request', (r) => { if (r.method() === 'POST' && r.url().endsWith(`/api/timelines/${tl.id}/edit`)) sent.push(JSON.parse(r.postData())); });
  await focus(p, tl.id);

  const box = (id) => p.locator(`${T}.tl-clip[data-clip="${id}"]`).boundingBox();
  const mid = async (id) => { const r = await box(id); return [r.x + r.width / 2, r.y + r.height / 2]; };
  const selected = async () => (await H.view()).selected.map((i) => name[i] || i).sort();
  const shown = () => p.$$eval(T + '.tl-clip.sel', (ns) => ns.length);
  const click = async (id, mods = []) => {
    for (const m of mods) await p.keyboard.down(m);
    await p.mouse.click(...(await mid(id)));
    for (const m of mods) await p.keyboard.up(m);
    await p.waitForTimeout(80);
  };
  const settle = () => p.waitForTimeout(800);
  const ra = await box(a), k = ra.width / 2;
  const inner = await p.locator(T + '.tl-inner').boundingBox();
  const xAt = (t) => inner.x + t * k;
  const yOf = async (track) => { const r = await p.locator(`${T}.tl-lane[data-track="${track}"]`).boundingBox(); return r.y + r.height / 2; };
  const [v1, v2] = t0.tracks.map((x) => x.id);

  await click(a);
  ok('a click selects the clip', same(await selected(), ['a']) && await shown() === 1, await selected());
  await p.mouse.move(...(await mid(b))); await p.mouse.down(); await p.waitForTimeout(150);
  const pressed = await selected();
  await p.mouse.up(); await p.waitForTimeout(80);
  ok('pressing alone selects nothing; let go, it\'s a click: that clip alone',
    same(pressed, ['a']) && same(await selected(), ['b']), [pressed, await selected()]);
  await click(c, ['Shift']);
  ok('Shift-click adds', same(await selected(), ['b', 'c']), await selected());
  await click(b, ['Control']);
  ok('Ctrl-click takes away', same(await selected(), ['c']), await selected());
  await p.keyboard.press('Escape');
  ok('Esc: nothing selected', same(await selected(), []) && await shown() === 0, await selected());
  await p.keyboard.press('Control+a');
  ok('Ctrl+A: all of them', same(await selected(), ['a', 'b', 'c', 'd', 'e', 'f']) && await shown() === 6, await selected());
  await p.keyboard.press('Escape');

  const y1 = await yOf(v1), y2 = await yOf(v2);
  await p.mouse.move(xAt(4.5), y1); await p.mouse.down();
  for (let i = 1; i <= 6; i++) await p.mouse.move(xAt(4.5 + 2 * i / 6), y1 + (y2 - y1) * i / 6);
  const marquee = await p.locator(T + '.tl-marquee').count();
  await p.mouse.up(); await p.waitForTimeout(100);
  ok('a box from the gap on V1 to V2: the clips it touches', marquee === 1 && same(await selected(), ['c', 'f']), [marquee, await selected()]);
  ok('the box is gone once let go', await p.locator(T + '.tl-marquee').count() === 0);
  await p.keyboard.down('Shift'); await p.mouse.move(xAt(0.2), y2 + 8); await p.mouse.down();
  for (let i = 1; i <= 4; i++) await p.mouse.move(xAt(0.2 + i * 0.3), y2 + 8);
  await p.mouse.up(); await p.keyboard.up('Shift'); await p.waitForTimeout(100);
  ok('with Shift, a box adds to it', same(await selected(), ['c', 'e', 'f']), await selected());
  ok('drawing boxes changed nothing', sent.length === 0, sent);

  await click(b, ['Alt']);
  ok('Alt-click: it and what\'s after it on its track', same(await selected(), ['b', 'c', 'd']), await selected());
  await click(b, ['Alt', 'Shift']);
  ok('Alt-Shift-click: on every track', same(await selected(), ['b', 'c', 'd', 'f']), await selected());
  await H.seek(5);
  await p.keyboard.press('a');
  ok('A: everything from the playhead on', same(await selected(), ['c', 'd', 'f']), await selected());
  await p.mouse.click(...(await mid(c)), { button: 'right' }); await p.waitForTimeout(150);
  const items = await p.$$eval('.tl-menu-item .tl-menu-label', (ns) => ns.map((n) => n.textContent));
  ok('a clip\'s menu offers selecting from it on',
    items.includes('Select this and what’s after it') && items.includes('… on every track') && items.includes('Remove 3 clips'), items);
  await p.keyboard.press('Escape'); await p.mouse.click(5, 880); await p.waitForTimeout(100);

  await click(c); await click(d, ['Shift']);
  // Held back, to see what's shown before the server answers.
  await p.route(`**/api/timelines/${tl.id}/edit`, async (r) => { await new Promise((ok2) => setTimeout(ok2, 1000)); await r.continue(); });
  sent.length = 0;
  let [cx, cy] = await mid(c);
  await p.mouse.move(cx, cy); await p.mouse.down();
  for (let i = 1; i <= 8; i++) await p.mouse.move(cx + k * i / 8, cy);
  const snapped = await p.locator(T + '.tl-snap').count();
  await p.mouse.up(); await p.waitForTimeout(150);
  const before = [(await box(c)).x, (await box(d)).x, (await box(a)).x];
  ok('dragged: both shown moved at once, before the server answers',
    Math.abs(before[0] - before[2] - 6 * k) < 1.5 && Math.abs(before[1] - before[0] - 3 * k) < 1.5,
    [before, k]);
  await p.waitForTimeout(1500); await p.unroute(`**/api/timelines/${tl.id}/edit`);
  let now = places(await get());
  ok('the server has them a second later, the rest as it was',
    same(now.c, ['V1', 6, 8]) && same(now.d, ['V1', 9, 11]) && same(now.b, ['V1', 2, 4]) && same(now.f, ['V2', 6, 8]), now);
  ok('one move_clips edit, with a key', sent.length === 1 && sent[0].ops[0].op === 'move_clips' && near(sent[0].ops[0].by, 1) && !!sent[0].key, sent);
  ok('a line showed where it snapped (to f\'s start)', snapped === 1, snapped);
  ok('still selected after', same(await selected(), ['c', 'd']), await selected());

  const refusal = JSON.stringify({ error: 'they\'d run into something: they can move at most 0 s later' });
  await p.route(`**/api/timelines/${tl.id}/edit`, (r) => r.fulfill({ status: 400, contentType: 'application/json', body: refusal }));
  [cx, cy] = await mid(c);
  await p.mouse.move(cx, cy); await p.mouse.down();
  for (let i = 1; i <= 6; i++) await p.mouse.move(cx + k * 0.5 * i / 6, cy);
  await p.mouse.up(); await p.waitForTimeout(500);
  await p.unroute(`**/api/timelines/${tl.id}/edit`);
  const toast = await p.locator('#toast').textContent();
  const cBox = await box(c);
  ok('refused: back where they were, and the reason said',
    Math.abs(cBox.x - (cx - cBox.width / 2)) < 2 && /run into something/.test(toast),
    [toast, cBox.x, cx]);
  await p.keyboard.press('Control+z'); await settle();
  now = places(await get());
  ok('a refused drag leaves no undo step: ⌘Z undoes the one before', same(now.c, ['V1', 5, 7]) && same(now.d, ['V1', 8, 10]), now);
  await p.keyboard.press('Control+Shift+z'); await settle();
  now = places(await get());
  ok('redone', same(now.c, ['V1', 6, 8]) && same(now.d, ['V1', 9, 11]), now);

  await click(d);
  sent.length = 0;
  const dx0 = (await box(d)).x;
  await p.keyboard.press('.');
  const dx1 = (await box(d)).x;
  for (let i = 0; i < 4; i++) await p.keyboard.press('.');
  const sentSoon = sent.length;
  await settle();
  now = places(await get());
  ok('a press shows at once (a frame on)', Math.abs(dx1 - dx0 - k / 25) < 0.6, [dx0, dx1, k / 25]);
  ok('5 quick presses: one edit, sent once they rest',
    sentSoon === 0 && sent.length === 1 && sent[0].ops.length === 1 && sent[0].ops[0].op === 'move_clips',
    [sentSoon, sent]);
  ok('moved exactly 5 frames', same(now.d, ['V1', 9.2, 11.2]), now.d);
  await p.keyboard.press('Control+z'); await settle();
  now = places(await get());
  ok('one undo: all 5 frames back', same(now.d, ['V1', 9, 11]), now.d);
  await p.keyboard.press('Control+Shift+z'); await settle();
  now = places(await get());
  ok('redo: on again', same(now.d, ['V1', 9.2, 11.2]), now.d);
  for (let i = 0; i < 3; i++) await p.keyboard.press('.');
  await p.keyboard.press('Control+z'); await settle();
  now = places(await get());
  ok('undo straight after a burst: that burst undone', same(now.d, ['V1', 9.2, 11.2]), now.d);
  sent.length = 0;
  await p.keyboard.press('<'); await settle();
  now = places(await get());
  ok('Shift+, (<): a second earlier, one edit', same(now.d, ['V1', 8.2, 10.2]) && sent.length === 1, [now.d, sent.length]);
  await p.keyboard.press('ArrowDown'); await settle();
  now = places(await get());
  ok('↓: onto the track below', same(now.d, ['V2', 8.2, 10.2]), now.d);
  await p.keyboard.press('ArrowUp'); await settle();
  await click(c);
  for (let i = 0; i < 60; i++) await p.keyboard.press(',');
  await settle();
  now = places(await get());
  ok('nudged into a clip: stops against it', same(now.c, ['V1', 4, 6]), now.c);

  await p.keyboard.press('Escape');
  const ph = async () => (await H.status()).t;
  await H.seek(2);
  await p.keyboard.press('ArrowRight'); const r1 = await ph();
  await p.keyboard.press('Shift+ArrowRight'); const r2 = await ph();
  await p.keyboard.press('ArrowLeft'); const r3 = await ph();
  ok('nothing selected: ← → a frame, with Shift a second', near(r1, 2.04) && near(r2, 3.04) && near(r3, 3), [r1, r2, r3]);
  await p.keyboard.press('.'); await p.keyboard.press('.'); await p.keyboard.press(','); const r0 = await ph();
  ok('nothing selected: , and . a frame too', near(r0, 3.04), r0);
  await H.seek(3);
  await click(c); sent.length = 0;
  await p.keyboard.press('ArrowRight'); const r4 = await ph();
  await p.keyboard.press('ArrowLeft'); await p.keyboard.press('ArrowLeft'); const r5 = await ph();
  await settle();
  ok('← → step the playhead even with a clip selected (and move nothing)', near(r4, 3.04) && near(r5, 2.96) && sent.length === 0, [r4, r5, sent.length]);
  await p.keyboard.press('Alt+ArrowRight'); const r6 = await ph();
  ok('Alt+→: to the next clip edge', near(r6, 3), r6);

  const t8 = places(await get());
  await click(e); await click(f, ['Shift']);
  await p.keyboard.press('Delete'); await settle();
  now = places(await get());
  ok('Delete: the selected clips gone, the rest as it was', !now.e && !now.f && same(now.c, t8.c) && same(now.d, t8.d), now);
  await p.keyboard.press('Control+z'); await settle();
  ok('undone', same(places(await get()), t8));
  await click(a); await click(b, ['Shift']);
  await p.keyboard.press('Shift+Delete'); await settle();
  now = places(await get());
  ok('Shift+Delete: gone, and what was after them on the track moved back over the gap',
    !now.a && !now.b && same(now.c, ['V1', 0, 2]) && same(now.d, ['V1', 4.2, 6.2]) && same(now.e, t8.e), now);
  await p.keyboard.press('Control+z'); await settle();
  ok('undone too', same(places(await get()), t8));

  await api('POST', `/api/timelines/${tl.id}/edit`, { ops: [{ op: 'update_clip', clip: f, start: 9 }] });
  await p.waitForFunction(([id, f]) => moodboard.timeline(id).view().timeline.tracks[1].clips.some((x) => x.id === f && x.start === 9), [tl.id, f]);
  const t9 = places(await get());   // V1: a 0–2, b 2–4, c 4–6, d 8.2–10.2; V2: e 1–3, f 9–11
  await p.mouse.dblclick(xAt(7), y1); await settle();
  now = places(await get());
  ok('double-clicked a gap: closed', same(now.d, ['V1', 6, 8]) && same(now.c, t9.c), [t9.d, now.d]);
  await p.keyboard.press('Control+z'); await settle();
  await p.mouse.click(xAt(7), y1, { button: 'right' }); await p.waitForTimeout(150);
  const gapItems = await p.$$eval('.tl-menu-item .tl-menu-label', (ns) => ns.map((n) => n.textContent));
  ok('a gap\'s menu: close it, here or on every track',
    gapItems.some((x) => /^Close this gap/.test(x)) && gapItems.includes('Close it on every track'),
    gapItems);
  await p.locator('.tl-menu-item', { hasText: 'Close it on every track' }).click(); await settle();
  now = places(await get());
  ok('closed on every track: what\'s after it on V2 moved back with it',
    same(now.d, ['V1', 6, 8]) && same(now.f, ['V2', 6.8, 8.8]) && same(now.e, t9.e),
    [t9, now]);
  await p.keyboard.press('Escape');

  const t9b = places(await get());
  const [bx, by] = await mid(b);
  await p.keyboard.down('Alt'); await p.mouse.move(bx, by); await p.mouse.down();
  for (let i = 1; i <= 6; i++) await p.mouse.move(bx + k * 0.4 * i / 6, by);
  await p.mouse.up(); await p.keyboard.up('Alt'); await settle();
  now = places(await get());
  const later = (x) => [x[0], +(x[1] + 0.4).toFixed(3), +(x[2] + 0.4).toFixed(3)];
  const together = same(now.b, later(t9b.b)) && same(now.c, later(t9b.c)) && same(now.d, later(t9b.d));
  ok('Alt-drag: it and what\'s after it on its track moved, the rest not', together && same(now.a, t9b.a) && same(now.f, t9b.f), [t9b, now]);
  ok('and nothing got selected for it', same(await selected(), []), await selected());

  await click(d);
  const t10 = places(await get());
  let tries = 0, says = '';
  await p.route(`**/api/timelines/${tl.id}/edit`, async (r) => {
    tries++;
    if (tries === 1) { await r.fetch(); return r.abort('failed'); }   // made, but its answer is lost
    // This one never gets there.
    if (tries === 2) {
      await new Promise((ok2) => setTimeout(ok2, 300));
      says = await p.locator(T + '.tl-sync').textContent();
      return r.abort('failed');
    }
    return r.continue();
  });
  sent.length = 0;
  await p.keyboard.press('.');
  for (let i = 0; i < 40 && tries < 3; i++) await p.waitForTimeout(100);
  await settle(); await p.unroute(`**/api/timelines/${tl.id}/edit`);
  now = places(await get());
  ok('sent again while it doesn\'t get through, with the same key',
    tries === 3 && sent.length === 3 && sent.every((x) => x.key === sent[0].key),
    [tries, sent.map((x) => x.key)]);
  ok('made once: a frame on, not two', same(now.d, [t10.d[0], +(t10.d[1] + 0.04).toFixed(3), +(t10.d[2] + 0.04).toFixed(3)]), [t10.d, now.d]);
  ok('meanwhile the bar says it isn\'t getting through', /Not getting through/.test(says), says);
  ok('and then nothing', (await p.locator(T + '.tl-sync').textContent()) === '');

  await p.keyboard.press('?'); await p.waitForTimeout(100);
  const help = await p.locator('.tl-help').textContent().catch(() => '');
  ok('? shows the keys', /Select all/.test(help) && /everything after/.test(help), help.slice(0, 80));
  await shot(p, 'help');
  await p.keyboard.press('Escape');
  ok('Esc hides them', await p.locator('.tl-help').count() === 0);
  await p.keyboard.press('g'); await p.keyboard.type('0:03.05'); await p.keyboard.press('Enter'); await p.waitForTimeout(100);
  ok('G and a time typed: the playhead there', near(await ph(), 3.2), await ph());
  await p.keyboard.press('g'); await p.keyboard.type('+1.6'); await p.keyboard.press('Enter'); await p.waitForTimeout(100);
  ok('and from where it is', near(await ph(), 4.8), await ph());
  const zoom = async () => (await H.view()).zoom;
  await p.keyboard.press('='); await p.keyboard.press('='); const z1 = await zoom();
  await p.keyboard.press('\\'); const z2 = await zoom();
  ok('= zooms in, \\ shows all of it', z1 === 4 && z2 === 1, [z1, z2]);

  await p.keyboard.press('\\');
  await H.seek(0.5);
  for (let i = 0; i < 3; i++) await p.keyboard.press('=');
  const along = () => p.evaluate((s) => document.querySelector(s + '.tl-scroll').scrollLeft, T);
  await p.waitForTimeout(300);
  const l0 = await along();
  await p.keyboard.press(' ');
  for (let i = 0; i < 50 && await along() === l0; i++) await p.waitForTimeout(100);
  const l1 = await along(), v12 = await H.view(), head = (await H.status()).t * v12.pxPerSecond - l1;
  await p.keyboard.press(' ');
  ok('playing: the tracks follow the playhead', l1 > l0 && head >= 0 && head < 200, [l0, l1, head]);

  await shot(p, 'select');
  ok('no errors', !errors.length, errors);
});

// What's in a zone is worked out twice: by the server (`zone_tags`, which
// assistants and searches go by) and by the page (what it outlines while a
// zone is drawn or moved, and what moves with it). On any board both must
// agree: texts of every kind, line breaks at the end (a50a803), wide
// characters, pictures of any shape, and items right on a zone's edge.
const { test } = require('node:test'), { setup, assert, png } = require('./helpers');
const t = setup({ name: 'zones-agree' });
// The page's own code for it, as it is in web/ (node loads it as it is).
const geometry = import('../../web/lib/geometry.js');

// (the same every run: a failure can be run again)
let seed = 7;
const rand = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const pick = (a) => a[Math.floor(rand() * a.length)];
const int = (a, b) => a + Math.floor(rand() * (b - a + 1));
const PIECES = ['word', 'a', ' ', '\n', '\n\n', 'longer words here ', '漢字', '😀', 'é', 'İ', 'tab\t', 'x'.repeat(40)];
const text = () => { let s = ''; for (let n = int(1, 8); n--;) s += pick(PIECES); return s.trim() ? s : 'x'; };

test('the server and the page agree on what is in each zone', async () => {
  const { itemsIn, roughHeight } = await geometry;
  for (let round = 0; round < 4; round++) {
    await t.post('/api/create', { name: 'agree ' + round });
    for (let n = 0; n < 40; n++) {
      const at = { x: int(-50, 900), y: int(-50, 900), w: int(20, 500) };
      if (rand() < 0.65) {
        const it = await t.text(text() + (rand() < 0.3 ? '\n' : ''), { ...at, ...(rand() < 0.5 ? { font: int(6, 90) } : {}) });
        if (rand() < 0.2) await t.patch('/api/items/' + it.id, { text: text() + '\n' });
      } else {
        const r = await t.call('POST', `/api/images?x=${at.x}&y=${at.y}&w=${at.w}`, png(int(1, 60), int(1, 60)), { 'content-type': 'image/png' });
        assert.equal(r.status, 200, JSON.stringify(r.body));
      }
    }
    const items = (await t.get('/api/board')).items;
    // Zones anywhere, and zones whose edge is right on an item's middle.
    const want = [];
    for (let n = 0; n < 14; n++) {
      let z = { x: int(-100, 800), y: int(-100, 800), w: int(20, 700), h: int(20, 700) };
      if (n % 2) {
        const it = pick(items), mx = it.x + it.w / 2, my = it.y + roughHeight(it) / 2;
        z = pick([{ x: mx, y: my, w: 200, h: 200 }, { x: mx - 200, y: my - 200, w: 200, h: 200 }, { x: mx - 100, y: my, w: 200, h: 40 }]);
      }
      want.push(await t.post('/api/zones', { tag: `zone ${round}.${n}`, ...z }));
    }
    const now = new Map((await t.get('/api/board')).items.map((i) => [i.id, i]));
    for (const z of want) {
      const byServer = [...now.values()].filter((i) => (i.zone_tags ?? []).includes(z.tag)).map((i) => i.id).sort();
      assert.deepEqual(byServer, itemsIn(z, items).sort(), `zone ${JSON.stringify(z)}`);
    }
  }
});

test('items just inside and just outside a zone\'s edge', async () => {
  const { itemsIn, roughHeight } = await geometry;
  await t.post('/api/create', { name: 'edge' });
  const zone = await t.post('/api/zones', { tag: 'Edge', x: 0, y: 0, w: 2000, h: 400 });
  // Texts and pictures whose middle is 3 above or below the zone's bottom edge.
  const texts = [['a few words', 28, 300], ['a longer text that takes several lines at this width', 28, 160], ['two\nlines', 40, 200], ['tiny', 12, 80]];
  const pictures = [[400, 300, 240], [300, 600, 150], [500, 500, 90]];
  let x = 0;
  const near = (it, off) => t.patch('/api/items/' + it.id, { x: (x += 130), y: Math.round(400 - roughHeight(it) / 2 + off) });
  for (const off of [-3, 3]) {
    for (const [text, font, w] of texts) await near(await t.patch('/api/items/' + (await t.text(text, { x: 5000, y: 5000, w })).id, { font }), off);
    for (const [pw, ph, w] of pictures) await near(await t.patch('/api/items/' + (await t.upload(png(pw, ph), 'name=p.png&x=5000&y=5000')).id, { w }), off);
  }
  const items = (await t.get('/api/board')).items;
  const page = itemsIn(zone, items).sort();
  const server = items.filter((i) => (i.zone_tags || []).includes(zone.tag)).map((i) => i.id).sort();
  assert.equal(page.length, texts.length + pictures.length);   // (the ones above the edge)
  assert.deepEqual(page, server);
});

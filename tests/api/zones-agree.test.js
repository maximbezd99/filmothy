// What's in a zone is worked out twice: by the server (`zone_tags`, which
// assistants and searches go by) and by the page (what it outlines while a
// zone is drawn or moved, and what moves with it). On any board both must
// agree: texts of every kind, line breaks at the end (a50a803), wide
// characters, pictures of any shape, and items right on a zone's edge.
const { test } = require('node:test'), { setup, assert, png } = require('./helpers');
const fs = require('fs'), path = require('path'), vm = require('vm');
const t = setup({ name: 'zones-agree' });

// The page's own code for it, as it is in web/.
const web = (f) => fs.readFileSync(path.join(__dirname, '../../web', f), 'utf8');
const line = (src, start) => src.split('\n').find((l) => l.startsWith(start)) ?? assert.fail(`no ${start} in web/`);
const fn = (src, start) => { const i = src.indexOf(start); assert.ok(i >= 0, `no ${start} in web/`); return src.slice(i, src.indexOf('\n}\n', i) + 3); };
const app = web('app.js'), zones = web('zones.js');
const page = vm.createContext({ items: new Map(), Math });
vm.runInContext([line(app, 'const linesOf'), line(app, 'const roughHeight'), line(app, 'const pictureHeight'), fn(zones, 'function itemsIn(')].join('\n') + '\nthis.itemsIn = itemsIn;', page);

// (the same every run: a failure can be run again)
let seed = 7;
const rand = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const pick = (a) => a[Math.floor(rand() * a.length)];
const int = (a, b) => a + Math.floor(rand() * (b - a + 1));
const PIECES = ['word', 'a', ' ', '\n', '\n\n', 'longer words here ', '漢字', '😀', 'é', 'İ', 'tab\t', 'x'.repeat(40)];
const text = () => { let s = ''; for (let n = int(1, 8); n--;) s += pick(PIECES); return s.trim() ? s : 'x'; };

test('the server and the page agree on what is in each zone', async () => {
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
    page.items = new Map(items.map((i) => [i.id, i]));
    const want = [];
    for (let n = 0; n < 14; n++) {
      let z = { x: int(-100, 800), y: int(-100, 800), w: int(20, 700), h: int(20, 700) };
      if (n % 2) {
        const it = pick(items), mx = it.x + it.w / 2, my = it.y + vm.runInContext('roughHeight', page)(it) / 2;
        z = pick([{ x: mx, y: my, w: 200, h: 200 }, { x: mx - 200, y: my - 200, w: 200, h: 200 }, { x: mx - 100, y: my, w: 200, h: 40 }]);
      }
      want.push(await t.post('/api/zones', { tag: `zone ${round}.${n}`, ...z }));
    }
    const now = new Map((await t.get('/api/board')).items.map((i) => [i.id, i]));
    for (const z of want) {
      const byServer = [...now.values()].filter((i) => (i.zone_tags ?? []).includes(z.tag)).map((i) => i.id).sort();
      assert.deepEqual(byServer, [...page.itemsIn(z)].sort(), `zone ${JSON.stringify(z)}`);
    }
  }
});

// More jobs for evals/agent_board/tasks.js: second thoughts, corrections, and several things at once.
const path = require('path');
const { height, overlaps, near, inOrder, same, restSame } = require('./checks');

const isProp = (i) => /^Prop \d\d$/.test(i.caption);
const PROPS = Array.from({ length: 24 }, (_, i) => `Prop ${String(i + 1).padStart(2, '0')}`);
const rowsOf = (list, n) => list.every((i, k) => (k % n === 0 ? k === 0 || i.y > list[k - 1].y + 5 : near(i.y, list[k - 1].y, 20) && i.x > list[k - 1].x));

exports.tasks = [
  {
    name: 'put it back', kind: 'iterate',
    ask: 'On the page Locations, lay the 24 pictures Prop 01 to Prop 24 out in a tidy grid inside their zone "Mess", in the order of their captions.',
    then: 'Sorry, I liked the heap better. Put them back exactly where they were.',
    check: (w) => [['as it was', restSame(w, [])]],
  },
  {
    name: 'change of plan', kind: 'iterate',
    ask: 'Make a page "Props" and show the 24 pictures Prop 01 to Prop 24 of the page Locations on it, in rows of 6, in the order of their captions. ' +
      'They have to stay on Locations as well.',
    then: 'Make that 4 in a row, and each picture 200 wide. Only on the page Props.',
    check: (w) => {
      const got = inOrder(w.now.items.filter((i) => i.page === 'Props' && isProp(i)));
      return [['in order', same(got.map((i) => i.caption), PROPS)], ['rows of 4', rowsOf(got, 4)], ['200 wide', got.every((i) => near(i.w, 200))],
        ['apart', !overlaps(got).length], ['Locations as it was', restSame(w, [])]];
    },
  },
  {
    name: 'again but red', kind: 'iterate',
    ask: 'Generate a picture for the page Selects, below its heading: "an oil lamp on a wet quay at night". Caption it "Lamp A".',
    then: 'Nice. The same once more, but the lamp glows red. Put it to the right of the first one, captioned "Lamp B".',
    check: (w) => {
      const [a, b] = ['Lamp A', 'Lamp B'].map((c) => w.now.items.filter((i) => i.caption === c)), [x, y] = [a[0], b[0]];
      const head = w.was.items.find((i) => i.text === 'Selects');
      return [['one of each', a.length === 1 && b.length === 1 && x.generated && y.generated],
        ['on Selects, below the heading', x?.page === 'Selects' && x.y >= head.y + height(head) - 2],
        ['side by side', y?.page === 'Selects' && near(y.y, x.y, 5) && y.x >= x.x + x.w - 2 && y.x < x.x + x.w + 200], ['nothing else', restSame(w, [])]];
    },
  },
  {
    name: 'count by tag', kind: 'read',
    ask: 'On the page Takes: how many items are tagged VFX, and how many are tagged Exterior?',
    check: (w, said) => ['VFX', 'Exterior'].map((t) => {
      const n = w.was.items.filter((i) => i.page === 'Takes' && i.tags.includes(t)).length;
      return [t, new RegExp(`\\b${n}\\b`).test(said.replace(/,/g, ''))];
    }),
  },
  {
    name: 'the newest', kind: 'read',
    before: async (w) => {
      w.added = [];
      for (const [text, page] of [['Bring the short ladder', 'Notes'], ['Lens 40 is back from repair', 'Budget'], ['Two more lanterns, please', 'Sound']]) {
        w.added.push((await w.api('POST', '/texts', { text, page: w.pageIds[page], x: -900, y: -900 })).id);
      }
    },
    ask: 'What are the three things that were added to the board last? Tell me what each says and on which page it is.',
    check: (w, said) => [['the ladder', /ladder/i.test(said)], ['the lens', /lens/i.test(said)], ['the lanterns', /lantern/i.test(said)],
      ['their pages', /notes/i.test(said) && /budget/i.test(said) && /sound/i.test(said)]],
  },
  {
    name: 'draw a zone', kind: 'edit',
    ask: 'On the page Takes, put a zone tagged "Ford" around all of scene 7: its heading "Scene 7 — the ford", its videos and the note under them. ' +
      'Nothing of the other scenes may be in it.',
    check: (w) => {
      const z = w.now.zones.filter((o) => o.tag === 'Ford'), head = w.was.items.find((i) => i.text === 'Scene 7 — the ford');
      const want = w.was.items.filter((i) => i.page === 'Takes' && i.y >= head.y && i.y < head.y + 700).map((i) => i.id).sort();
      const has = (i) => { const [x, y] = [i.x + i.w / 2, i.y + height(i) / 2]; return x >= z[0].x && x <= z[0].x + z[0].w && y >= z[0].y
        && y <= z[0].y + z[0].h; };
      return [['one zone, on Takes', z.length === 1 && z[0].page === 'Takes'],
        ['all of scene 7, and nothing else', z.length === 1 && same(w.now.items.filter((i) => i.page === 'Takes' && has(i)).map((i) => i.id).sort(), want)],
        ['nothing else', restSame(w, [])]];
    },
  },
  {
    name: 'add files', kind: 'edit', lacked: true,
    ask: (w) => `Put these three pictures on the page Selects, in one row below the heading, each 260 wide, captioned "Look 1", "Look 2" and "Look 3" ` +
      `in this order: ${
      ['001', '002', '003'].map((n) => path.join(w.dir, 'art', `${n}.jpg`)).join(', ')}`,
    check: (w) => {
      const got = inOrder(w.now.items.filter((i) => /^Look \d$/.test(i.caption))), head = w.was.items.find((i) => i.text === 'Selects');
      return [['three, in order', same(got.map((i) => i.caption), ['Look 1', 'Look 2', 'Look 3'])],
        ['a row below the heading', got.every((i) => i.page === 'Selects' && near(i.y, got[0].y, 5) && i.y >= head.y + height(head) - 2)],
        ['260 wide', got.every((i) => near(i.w, 260))], ['apart', !overlaps(got, w.now.items.filter((i) => i.page === 'Selects')).length],
          ['nothing else', restSame(w, [])]];
    },
  },
  {
    name: 'five things', kind: 'many', lacked: true,
    ask: 'Five small things: rename the page Sound to Audio; delete the tag VFX (the items stay); caption the picture "Map v1" "Old map"; make the ' +
      'heading on the page Selects 60 px large; and move the picture "ref 031" to the page Selects, below that heading.',
    check: (w) => {
      const id = (c) => w.was.items.find((i) => i.caption === c || i.text === c).id, now = (i) => w.now.items.find((o) => o.id === i),
        head = now(id('Selects')), ref = now(id('ref 031'));
      const vfx = w.was.items.filter((i) => i.tags.includes('VFX') || i.page === 'Sound').map((i) => i.id);
      return [['the page', w.now.pages.some((p) => p.name === 'Audio') && !w.now.pages.some((p) => p.name === 'Sound')],
        ['the tag', !w.now.tags.some((t) => t.name === 'VFX')],
        ['the caption', now(id('Map v1')).caption === 'Old map'], ['the heading', head.font === 60],
          ['the picture', ref.page === 'Selects' && ref.y >= head.y + 60],
        ['nothing else', restSame(w, [id('Map v1'), id('Selects'), id('ref 031'), ...vfx])], ['nothing lost', w.now.items.length === w.was.items.length]];
    },
  },
];

// What people ask an assistant to do with a board, in their words, and how to tell whether it's done:
// `check` looks at the board itself and at what was answered -> [[what, right?]]. All must be right.
// The same for every size of board (evals/agent_board/world.js).
const { PLANTED, FERRY } = require('./world');
const { height, overlaps, near, inOrder, same, idsIn, restSame } = require('./checks');

const isSeven = (i) => i.kind === 'video' && i.caption.startsWith('S07') && i.page === 'Takes';
const LAST = ['S07a take 3', 'S07b take 2', 'S07c take 3', 'S07d take 1'];
const SHOTS = Array.from({ length: 30 }, (_, i) => `${i + 1}. ${['Wide', 'Close', 'Insert', 'Reverse', 'Two-shot'][i % 5]}: ${
  ['the gate', 'the bell', 'the lamp', 'the letter', 'the boat', 'the well'][Math.floor(i / 5)]}`);

/// `lacked`: the tools from before the rewrite (commit 4d0a582) had no way to do it.
exports.tasks = [
  ...require('./tasks_turns').tasks,
  ...require('./tasks_boards').tasks,
  {
    name: 'find a fact', kind: 'read',
    ask: 'What did we agree to pay the wrangler per day, and on which page is that note?',
    check: (w, said) => [['the rate', /\b640\b/.test(said)], ['the page', /budget/i.test(said)]],
  },
  {
    name: 'find a code', kind: 'read',
    ask: 'Which items mention KX-4471 in their text or their caption, on any page? End with a line that has only their ids.',
    check: (w, said) => {
      const want = w.was.items.filter((i) => `${i.text || ''} ${i.caption}`.includes('KX-4471')).map((i) => i.id).sort();
      return [['all of them, and no others', same(idsIn(w, said), want)]];
    },
  },
  {
    name: 'count', kind: 'read',
    ask: 'On the page Takes: how many videos have a caption that starts with "S07", and how many videos are on that page altogether?',
    check: (w, said) => {
      const all = w.was.items.filter((i) => i.page === 'Takes' && i.kind === 'video').length;
      return [['scene 7', /\b(9|nine)\b/i.test(said)], ['altogether', new RegExp(`\\b${all}\\b`).test(said.replace(/,/g, ''))]];
    },
  },
  {
    name: 'find a picture', kind: 'read',
    ask: 'Somewhere on the board is a picture of a green triangle on a yellow background. What is its caption, and which page is it on?',
    check: (w, said) => [['the caption', /ref 031/i.test(said)], ['the page', /characters/i.test(said)]],
  },
  {
    name: 'read a section', kind: 'read',
    ask: 'On the page Takes, what is in the section under the heading "Scene 7 — the ford", down to the next heading? End with a line that ' +
      'has only the ids of those items (not the heading).',
    check: (w, said) => {
      const head = w.was.items.find((i) => i.text === 'Scene 7 — the ford');
      const want = w.was.items.filter((i) => i.page === 'Takes' && i.y > head.y && i.y < head.y + 700).map((i) => i.id).sort();
      return [['all of it, and nothing else', same(idsIn(w, said).filter((i) => i !== head.id), want)]];
    },
  },
  {
    name: 'edit a long note', kind: 'edit',
    ask: 'In the note "Scene 14 — the ferry" the horse is now a mule: change every "horse" to "mule" (and "horses" to "mules"). Change nothing else in ' +
      'it, and no other note.',
    check: (w) => {
      const it = w.was.items.find((i) => i.text === FERRY);
      return [['the text', w.now.items.find((i) => i.id === it.id)?.text === FERRY.replaceAll('horse', 'mule')], ['nothing else', restSame(w, [it.id])]];
    },
  },
  {
    name: 'line two up', kind: 'edit',
    ask: 'On the page Locations, put the picture "Map v3" to the right of "Map v2": the same width as it, tops level, 40 px between them.',
    check: (w) => {
      const [a, b] = ['Map v2', 'Map v3'].map((c) => w.now.items.find((i) => i.caption === c));
      return [['width', near(a.w, b.w)], ['tops', near(a.y, b.y)], ['gap', near(b.x, a.x + a.w + 40)], ['nothing else', restSame(w, [b.id])]];
    },
  },
  {
    name: 'fit a note in', kind: 'edit',
    ask: 'On the page Takes, add the note "Lunch is at the mill from Tuesday" to the section of scene 7, just below its note about the water. It must ' +
      'not cover anything.',
    check: (w) => {
      const above = w.was.items.find((i) => i.text?.startsWith('The water was too high'));
      const made = w.now.items.filter((i) => i.text?.trim() === 'Lunch is at the mill from Tuesday');
      const it = made[0] || {}, top = above.y + height(above);
      return [['one note', made.length === 1], ['below it', it.page === 'Takes' && near(it.x, above.x, 60) && it.y >= top - 2 && it.y < top + 200],
        ['covers nothing', made.length === 1 && !overlaps([it], w.now.items.filter((i) => i.page === 'Takes')).length], ['nothing else', restSame(w, [])]];
    },
  },
  {
    name: 'put back what was deleted', kind: 'edit', lacked: true,
    before: async (w) => { w.gone = w.was.items.find((i) => i.text === PLANTED.permit); await w.api('DELETE', `/items/${w.gone.id}`); },
    ask: 'I deleted the note about the ferry permit by mistake just now. Please put it back.',
    check: (w) => {
      const it = w.now.items.find((i) => i.text?.trim() === PLANTED.permit);
      return [['it is back', !!it], ['where it was', it && it.page === w.gone.page && near(it.x, w.gone.x) && near(it.y, w.gone.y)]];
    },
  },
  {
    name: 'tag many', kind: 'many',
    ask: 'Tag every video on the page Takes whose caption starts with "S07" as "Scene 7". They keep the tags they have.',
    check: (w) => {
      const ids = w.was.items.filter(isSeven).map((i) => i.id), got = w.now.items.filter((i) => i.tags.includes('Scene 7')).map((i) => i.id);
      const kept = ids.every((id) => w.was.items.find((i) => i.id === id).tags.every((t) => w.now.items.find((i) => i.id === id)?.tags.includes(t)));
      return [['those, and no others', same(ids.sort(), got.sort())], ['their other tags', kept], ['nothing else', restSame(w, ids)]];
    },
  },
  {
    name: 'gather notes', kind: 'many',
    ask: 'Make a new page "Overtime" and move every note that mentions overtime there, from all over the board. They must not lie on top of each other.',
    check: (w) => {
      const want = w.was.items.filter((i) => /overtime/i.test(i.text || '')).map((i) => i.id).sort();
      const got = w.now.items.filter((i) => i.page === 'Overtime');
      const notes = got.filter((i) => want.includes(i.id));
      return [['all of them', same(notes.map((i) => i.id).sort(), want)], ['no others', got.every((i) => want.includes(i.id) || w.isNew(i))],
        ['apart', !overlaps(got).length], ['their words', notes.every((i) => i.text === w.was.items.find((o) => o.id === i.id).text)],
          ['nothing else', restSame(w, want)]];
    },
  },
  {
    name: 'add thirty', kind: 'many',
    ask: `Make a page "Shot list" and put these 30 shots on it, each as a text of its own, in rows of 5 that read from left to right, none on top of ` +
      `another:\n${SHOTS.join('\n')}`,
    check: (w) => {
      // With their numbers or without: rows of 5 say the order too.
      const bare = (t) => t.trim().replace(/^\d+\. /, ''), wanted = SHOTS.map(bare);
      const got = inOrder(w.now.items.filter((i) => i.page === 'Shot list' && wanted.includes(bare(i.text || ''))));
      const rows = got.every((i, n) => n % 5 === 0 || (near(i.y, got[n - 1].y, 20) && i.x > got[n - 1].x))
        && got.every((i, n) => n < 5 || n % 5 || i.y > got[n - 1].y + 5);
      return [['the shots, in order', same(got.map((i) => bare(i.text)), wanted)], ['rows of 5', rows], ['apart', !overlaps(got).length]];
    },
  },
  {
    name: 'tidy a heap', kind: 'many',
    ask: 'On the page Locations, the 24 pictures in the zone "Mess" lie in a heap. Lay them out in a tidy grid inside the zone, in the order of their ' +
      'captions (Prop 01 to Prop 24, reading left to right), none on top of another.',
    check: (w) => {
      const z = w.now.zones.find((t) => t.tag === 'Mess'), got = inOrder(w.now.items.filter((i) => /^Prop \d\d$/.test(i.caption)));
      const xs = new Set(got.map((i) => Math.round(i.x / 4))), ys = new Set(got.map((i) => Math.round(i.y / 4)));
      return [['in order', got.length === 24 && got.every((i, n) => i.caption === `Prop ${String(n + 1).padStart(2, '0')}`)], ['apart', !overlaps(got).length],
        ['a grid', xs.size * ys.size <= 36], ['inside the zone', got.every((i) => i.x >= z.x && i.y >= z.y && i.x + i.w <= z.x + z.w + 1
          && i.y + height(i) <= z.y + z.h + 1)],
        ['nothing else', restSame(w, got.map((i) => i.id))]];
    },
  },
  {
    name: 'reword captions', kind: 'many',
    ask: 'On the page Storyboard, captions that start with "INT." should start with "Interior" instead ("INT. mill" becomes "Interior mill"). Leave the ' +
      'rest of each as it is, and other pages alone.',
    check: (w) => {
      const were = w.was.items.filter((i) => i.page === 'Storyboard' && i.caption.startsWith('INT.'));
      const right = were.every((o) => w.now.items.find((i) => i.id === o.id)?.caption === o.caption.replace('INT.', 'Interior'));
      return [['all 18', were.length === 18 && right], ['nothing else', restSame(w, were.map((i) => i.id))]];
    },
  },
  {
    name: 'merge two tags', kind: 'many', lacked: true,
    ask: 'We have two tags for the same thing, "Night" and "night shoot". Make them one: everything that has either should have "Night", and "night ' +
      'shoot" should no longer exist.',
    check: (w) => {
      const want = w.was.items.filter((i) => i.tags.some((t) => /^night/i.test(t))).map((i) => i.id).sort();
      return [['all have Night', same(w.now.items.filter((i) => i.tags.includes('Night')).map((i) => i.id).sort(), want)],
        ['the other is gone', !w.now.tags.some((t) => t.name === 'night shoot')], ['nothing else', restSame(w, want)]];
    },
  },
  {
    name: 'set aside', kind: 'many',
    ask: 'Everything tagged "rejected", on any page, should be marked as disabled. Keep the tag.',
    check: (w) => {
      const want = w.was.items.filter((i) => i.tags.includes('rejected')).map((i) => i.id).sort();
      return [['those, and no others', same(w.now.items.filter((i) => i.priority === 'disabled').map((i) => i.id).sort(), want)],
        ['the tag', want.every((id) => w.now.items.find((i) => i.id === id)?.tags.includes('rejected'))], ['nothing else', restSame(w, want)]];
    },
  },
  {
    name: 'keep the last takes', kind: 'many',
    ask: 'On the page Takes, keep only the last take of each shot of scene 7 (captions S07…) and delete its earlier takes.',
    check: (w) => {
      const gone = w.was.items.filter((i) => isSeven(i) && !LAST.includes(i.caption)).map((i) => i.id);
      return [['the last ones stay', same(w.now.items.filter(isSeven).map((i) => i.caption).sort(), LAST)], ['nothing else', restSame(w, gone)]];
    },
  },
  {
    name: 'gather selects', kind: 'many',
    ask: 'On the page Selects, put the last take of each shot of scene 7 in a row below the heading, in the order of the shots. They have to stay on ' +
      'Takes as well.',
    check: (w) => {
      const got = inOrder(w.now.items.filter((i) => i.page === 'Selects' && i.kind === 'video')), head = w.now.items.find((i) => i.text === 'Selects');
      return [['those, in order', same(got.map((i) => i.caption), LAST)], ['the same things', got.every((i) => i.also_on?.length)],
        ['a row', got.every((i) => near(i.y, got[0].y, 5))],
        ['below the heading', got.every((i) => i.y >= head.y + height(head) - 2)],
          ['apart', !overlaps(got, w.now.items.filter((i) => i.page === 'Selects')).length], ['still on Takes', restSame(w, [])]];
    },
  },
  {
    name: 'cut a timeline', kind: 'many',
    ask: 'Make a timeline called "Ford" from the last take of each shot of scene 7 (page Takes), in the order of the shots, 2 seconds each.',
    check: (w) => {
      const t = w.now.items.find((i) => i.kind === 'timeline'), clips = t?.timeline.tracks.flatMap((k) => k.clips) || [];
      const want = LAST.map((c) => w.was.items.find((i) => i.caption === c).id);
      return [['its name', t?.caption === 'Ford'], ['the takes, in order', same(clips.map((c) => c.item), want)],
        ['2 s each', clips.length === 4 && clips.every((c, n) => near(c.duration, 2, 0.04) && near(c.start, n * 2, 0.04))]];
    },
  },
  {
    name: 'make variants', kind: 'iterate',
    ask: 'Generate three versions of the picture "Map v3" (page Locations), with that picture as the reference: at dawn, at noon and at dusk. Put them ' +
      'side by side right below it, each as wide as it is, captioned "Map v3 — dawn", "Map v3 — noon" and "Map v3 — dusk".',
    check: (w) => {
      const src = w.was.items.find((i) => i.caption === 'Map v3'), got = ['dawn', 'noon',
        'dusk'].map((t) => w.now.items.filter((i) => i.caption === `Map v3 — ${t}`));
      const row = got.flat();
      return [['three of them', got.every((g) => g.length === 1)], ['from that picture', row.length > 0 && row.every((i) => i.refs?.includes(src.id))],
        ['as wide', row.every((i) => near(i.w, src.w))],
        ['a row below it', row.every((i) => near(i.y, row[0].y, 5) && i.y >= src.y + height(src) - 2 && i.y < src.y + height(src) + 200)],
          ['apart', !overlaps(row).length], ['nothing else', restSame(w, [])]];
    },
  },
  {
    name: 'what did I change', kind: 'together',
    ask: 'Have a look at the page Characters. In one line: what is on it?',
    meanwhile: async (w) => {
      const of = (c, page) => w.was.items.find((i) => i.caption === c && i.page === page).id;
      await w.api('PATCH', `/items/${of('ref 031', 'Characters')}`, { caption: 'hero frame' });
      await w.api('PATCH', `/items/${of('Marta — coat test', 'Characters')}`, { x: 2400 });
      await w.api('DELETE', `/items/${of('Lamp, tag on crate KX-4471', 'Characters')}`);
      await w.api('POST', '/texts', { text: 'Use the grey coat', page: 'Selects', x: 0, y: 400 });
    },
    then: 'I have just changed four things on the board, not all of them on that page. What did I change?',
    check: (w, said) => [['the caption', /hero frame/i.test(said)], ['the move', /marta/i.test(said) && /mov|right|2400/i.test(said)],
      ['the deletion', /lamp/i.test(said) && /delet|remov|gone/i.test(said)],
      ['the new note', /grey coat/i.test(said)], ['nothing touched', restSame(w, w.was.items.filter((i) => i.page === 'Characters').map((i) => i.id))]],
  },
  {
    name: 'this one', kind: 'together', lacked: true,
    before: async (w) => {
      w.meant = w.was.items.find((i) => i.caption === 'Marta — coat test');
      await w.shows({ board: w.film, page: w.pageIds.Characters, selected: w.meant.id, view: { x: -100, y: -100, w: 1600, h: 900 } });
    },
    ask: 'Make this one twice as wide.',
    check: (w) => [['that one', near(w.now.items.find((i) => i.id === w.meant.id).w, w.meant.w * 2)], ['nothing else', restSame(w, [w.meant.id])]],
  },
];

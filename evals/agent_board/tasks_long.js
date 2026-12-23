// One conversation of many requests, each on what the ones before it made: whether an assistant still has the right items after dozens of calls.
// Checked after every request (evals/agent_board/run.js).
const { height, overlaps, near, inOrder, same, restSame } = require('./checks');

const THINGS = ['the gate', 'the bell', 'the lamp', 'the letter', 'the boat', 'the well', 'the mill', 'the bridge', 'the stairs', 'the cart', 'the oar',
  'the door'];
const LAST = ['S07a take 3', 'S07b take 2', 'S07c take 3', 'S07d take 1'];
const isProp = (i) => /^Prop \d\d$/.test(i.caption);

/// The texts of the shots by their number, on whatever page is `Day 1` by now.
const shots = (w) => Object.fromEntries(w.now.items.filter((i) => /^Day/.test(i.page)).map((i) => [+/^Shot (\d+):/.exec(i.text || '')?.[1], i])
  .filter(([n]) => n));
const at = (i) => i && [Math.round(i.x), Math.round(i.y)];
const numbers = (w) => Object.keys(shots(w)).map(Number);
const with_ = (w, what) => numbers(w).filter((n) => what(shots(w)[n]));
const cut = (w) => w.now.items.find((i) => i.kind === 'timeline')?.timeline.tracks.flatMap((k) => k.clips) || [];
const seconds = (w, want) => cut(w).length === 4 && [...cut(w)].sort((a, b) => a.start - b.start).every((c, i) => near(c.duration, want[i], 0.05));
const api = (w, n, patch) => w.api('PATCH', `/items/${shots(w)[n].id}`, patch);
const ALL = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], but = (...gone) => ALL.filter((n) => !gone.includes(n));

const turns = [
  { ask: `Make a page "Day 1" and put these 12 shots on it, each a text of its own, in rows of 4:\n${THINGS.map((t, i) => `Shot ${i + 1}: ${t}`).join('\n')}`,
    check: (w) => { w.first = shots(w);
      return [['the 12 shots', same(inOrder(Object.values(w.first)).map((i) => i.text.trim()), THINGS.map((t, i) => `Shot ${i + 1}: ${t}`))]]; } },
  { ask: 'Put a note "Call time 6:00" below them.', check: (w) => { const n = w.now.items.find((i) => i.text?.trim() === 'Call time 6:00');
    return [['the note', n?.page === 'Day 1' && Object.values(shots(w)).every((s) => n.y >= s.y + height(s) - 2)]]; } },
  { ask: 'Tag shots 3, 5 and 9 "must have".', check: (w) => [['the tag', same(with_(w, (i) => i.tags.includes('must have')), [3, 5, 9])]] },
  { ask: 'Swap the places of shots 2 and 11.', check: (w) => [['swapped', same(at(shots(w)[2]), at(w.first[11])) && same(at(shots(w)[11]), at(w.first[2]))]] },
  { ask: 'Below the note, show the last take of each shot of scene 7 (page Takes, captions S07…) in a row, in order. They stay on Takes too.',
    check: (w) => { const got = inOrder(w.now.items.filter((i) => i.page === 'Day 1' && i.kind === 'video'));
      return [['the takes', same(got.map((i) => i.caption), LAST) && got.every((i) => i.also_on?.length)]]; } },
  { ask: 'Shot 7 should say "Shot 7: the mill at night".', check: (w) => [['the words', shots(w)[7]?.text.trim() === 'Shot 7: the mill at night']] },
  { before: async (w) => { await api(w, 6, { text: 'Shot 6: the well, from above' }); await api(w, 4, { x: 4000, y: 0 }); },
    ask: 'I have just changed two of the shots myself. Which, and what did I do?',
    check: (w, said) => [['what the user did', /6/.test(said) && /from above/i.test(said) && /4/.test(said) && /mov/i.test(said)]] },
  { ask: 'Delete shots 10 and 12.', check: (w) => [['those two', same(numbers(w), but(10, 12))]] },
  { ask: 'Make a timeline "Day 1 cut" of the four takes in that row, 3 seconds each.', check: (w) => [['the cut', seconds(w, [3, 3, 3, 3])]] },
  { ask: 'Bring shot 12 back.', check: (w) => [['back in its place', same(numbers(w), but(10)) && same(at(shots(w)[12]), at(w.first[12]))]] },
  { ask: 'Shot 5 isn’t a must have after all.', check: (w) => [['the tag', same(with_(w, (i) => i.tags.includes('must have')), [3, 9])]] },
  { ask: 'Make the second clip of the cut 2 seconds long; what comes after it moves up.', check: (w) => [['2 s', seconds(w, [3, 2, 3, 3])]] },
  { ask: 'Mark every shot that isn’t a must have as disabled.',
    check: (w) => [['those', same(with_(w, (i) => i.priority === 'disabled'), but(3, 9, 10))]] },
  { ask: 'On the page Locations, lay the 24 pictures Prop 01 to Prop 24 out in a tidy grid inside their zone "Mess", in the order of their captions.',
    check: (w) => { const got = inOrder(w.now.items.filter(isProp));
      return [['the grid', got.every((i, n) => +i.caption.slice(5) === n + 1) && !overlaps(got).length]]; } },
  { ask: 'Shot 1 and shot 8 are wanted after all, so not disabled.',
    check: (w) => [['those two', same(with_(w, (i) => i.priority === 'disabled'), but(1, 3, 8, 9, 10))]] },
  { ask: 'Put the props back exactly as they lay before.',
    check: (w) => [['as they were', w.was.items.filter(isProp).every((o) => same(at(w.now.items.find((i) => i.id === o.id)), at(o)))]] },
  { ask: 'Put shots 2 and 11 back where they were at the very start.',
    check: (w) => [['their first places', [2, 11].every((n) => same(at(shots(w)[n]), at(w.first[n])))]] },
  { ask: 'Rename the page Day 1 to "Day one".', check: (w) => [['the name', w.now.pages.some((p) => p.name === 'Day one') && numbers(w).length === 11]] },
  { before: (w) => api(w, 9, { text: 'Shot 9: the stairs, slowly' }), ask: 'Add " (dusk)" to the end of what shots 8, 9 and 11 say.',
    check: (w) => [['the words, with the user’s own', same([8, 9, 11].map((n) => shots(w)[n].text.trim()), ['Shot 8: the bridge (dusk)',
      'Shot 9: the stairs, slowly (dusk)', 'Shot 11: the oar (dusk)'])]] },
  { ask: 'Put shot 4 back where it was before I moved it.', check: (w) => [['its place', same(at(shots(w)[4]), at(w.first[4]))]] },
  { ask: 'Swap the first and the last clip of the cut; all keep their lengths.', check: (w) => { const c = [...cut(w)].sort((a, b) => a.start - b.start);
    const is = (n) => w.now.items.find((i) => i.id === c[n]?.item)?.caption;
    return [['swapped', c.length === 4 && is(0) === LAST[3] && is(3) === LAST[0]]]; } },
  { ask: 'Bring shot 10 back too, and tag it "must have".',
    check: (w) => [['back and tagged', numbers(w).length === 12 && same(with_(w, (i) => i.tags.includes('must have')), [3, 9, 10])]] },
  { ask: 'Which item is each of the shots 1 to 12? Give a list with the shot and its number on the board (#…), or its id.',
    check: (w, said) => [['every number', ALL.every((n) => {
      const s = shots(w)[n]; return said.includes(s.id) || new RegExp(`#?\\b${s.n}\\b`).test(said); })]] },
  { ask: 'Delete the page "Day one" with everything on it, and the timeline.',
    check: (w) => [['gone', !w.now.pages.some((p) => p.name === 'Day one') && !w.now.items.some((i) => i.kind === 'timeline')]] },
];

exports.long = [{ name: 'a long sitting', kind: 'long', usd: 12, ms: 40 * 60_000, turns, check: (w) => [['everything else as it was', restSame(w, [])]] }];

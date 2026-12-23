// What the user has in front of them, as an assistant is told it.
const { test } = require('node:test'), { setup, file, png, wait, assert } = require('./helpers');
const t = setup({ name: 'Film' });

const screens = () => t.get('/api/screens'), said = () => t.mcp('get_user_screen');
/// What a page of the app asks all the time, saying what it shows. Told at once, or waited for.
const shows = (tab, screen) => t.post('/api/sync?tab=' + tab, screen);
async function waits(tab, screen) {
  const cut = new AbortController(), headers = { 'content-type': 'application/json' }, { rev } = await shows(tab, screen);
  const says = { method: 'POST', headers, body: JSON.stringify(screen), signal: cut.signal };
  const asked = fetch(`${t.base}/api/sync?tab=${tab}&wait=${rev}`, says).catch(() => {});
  await wait(100);
  return { close: async () => { cut.abort(); await asked; await wait(100); } };
}
let film, other, third, pic, note, page;

test('nobody has it open', async () => {
  film = t.board;
  assert.deepEqual(await screens(), []);
  assert.equal(await said(), "The user doesn't have Filmothy open, and hasn't since it was started.");
  assert.doesNotMatch(await t.mcp('get_board'), /The user/);
});

test('the board, its page, what’s selected and what’s in sight', async () => {
  page = (await t.post('/pages', { name: 'Harbour' })).id;
  pic = await t.upload(png(40, 30), 'name=a.png&caption=Quay&x=100&y=100&w=200&page=' + page);
  note = await t.text('far off', { x: 9000, y: 9000, page });
  await shows('one', { board: film, page, selected: pic.id, view: { x: 0, y: 5, w: 900, h: 600 }, focused: true });
  assert.deepEqual(await screens(), [
    { board: film, page, selected: pic.id, view: { x: 0, y: 5, w: 900, h: 600 }, focused: true, idle: 0, open: true },
  ]);
  const text = await said();
  assert.match(text, /^Board \w+ "Film", page "Harbour" \(last used just now\)\nSelected: #1 image on Harbour 100,100 200×150 "Quay"/);
  assert.match(text, /In sight: 0,5 900×600 .*, 1 item:\n#1 image/); assert.doesNotMatch(text, /far off/);
  assert.match(await t.mcp('get_board'), /The user is on the page Harbour, has selected image #1 "Quay"/);
  assert.match(await t.mcp('list_boards'), /- \w+ "Film": 2 items, open in the user's browser/);
});

test('writing, a zone, a search, a timeline', async () => {
  await shows('one', { board: film, page, selected: note.id, writing: true });
  assert.match(await said(), /Selected: #2 .*"far off"\nThey're writing in it right now/);
  const zone = await t.post('/zones', { tag: 'Night', page, x: 0, y: 0, w: 400, h: 400 });
  await shows('one', { board: film, page, zone: zone.id, search: 'boats' });
  assert.match(await said(), new RegExp(`Selected: the zone Night \\(id ${zone.id}\\) at 0,0 400×400\nSearching the board for: boats`));
  const clip = await t.looked((await t.upload(file('clip.mp4'), 'name=c.mp4&page=' + page)).id);
  const made = await t.mcp('create_timeline', { name: 'Cut', ops: [{ op: 'add_clip', item: clip.n }], to: { page: 'Harbour' } });
  const timeline = await t.item(t.number(made));
  await shows('one', { board: film, page, selected: timeline.id, timeline: { at: 1.25, clips: ['c1'] } });
  assert.match(await said(), /Selected: #\d+ timeline .*\nIn that timeline, the playhead is at 1\.25 s, selected clips: c1/);
  await shows('one', { board: film, page });
  assert.match(await said(), /Nothing is selected/);
});

test('several tabs: the one in front and used last comes first; a closed one goes', async () => {
  other = (await t.post('/api/boards', { name: 'Other' })).id;
  const two = await waits('two', { board: other, focused: true }), three = await waits('three', { hidden: true });
  assert.deepEqual((await screens()).map((s) => s.board), [other, film, undefined]);
  assert.match(await said(),
    /^The user has 3 tabs .*\nBoard \w+ "Other" .*\nBoard \w+ "Film", .*\nThe list of boards \(last used .*, behind other windows or tabs now\)$/s);
  assert.deepEqual((await t.get('/api/boards')).map((b) => [b.name, b.open]).sort(), [['Film', true], ['Other', true]]);
  await two.close();
  assert.deepEqual((await screens()).map((s) => s.board), [film, undefined]);
  await three.close();
});

test('nothing an assistant does changes what the user sees', async () => {
  const before = (await screens()).map(({ idle, ...s }) => s);
  await t.mcp('create_board', { name: 'Third' }); await t.mcp('get_board', { board: other });
  third = await t.id('Third');
  await t.mcp('edit_board', { board: third, ops: [{ op: 'add_text', text: 'elsewhere' }] });
  assert.deepEqual((await screens()).map(({ idle, ...s }) => s), before);
});

test('closed: what it showed last, and that it’s closed; a board that’s gone too', async () => {
  const one = await waits('one', { board: third });
  await one.close();
  assert.deepEqual((await screens()).map((s) => [s.board, s.open]), [[third, false]]);
  assert.match(await said(), /^The user doesn't have Filmothy open now\. What it showed last, just now:\nBoard \w+ "Third"/);
  assert.doesNotMatch(await t.mcp('get_board', { board: third }), /The user is/);
  await t.delete('/api/boards/' + third);
  assert.match(await said(), /The board \w+, that's gone \(last used/);
});

test('many in sight: the nearest to its middle', async () => {
  await t.open('Film');
  const { id } = await t.post('/pages', { name: 'Crowd' });
  for (let n = 0; n < 30; n++) await t.text(`note ${n}`, { page: id, x: n * 400, y: 0, w: 300 });
  await shows('one', { board: film, page: id, view: { x: 5850, y: -200, w: 4000, h: 500 } });
  const text = await said();
  assert.match(text, /In sight: 5850,-200 4000×500 .*, 1\d items, from its middle outwards:/);
  const listed = [...text.matchAll(/"note (\d+)"/g)].map((m) => +m[1]);
  assert.ok(listed.includes(19)); assert.ok(!listed.includes(0) && !listed.includes(29));
  await shows('one', { board: film, page: id, view: { x: 0, y: -200, w: 12000, h: 900 } });
  assert.match(await said(), /30 items, the 12 nearest to its middle:/);
});

test('what it isn’t told', async () => {
  await t.refused(400, /pag/, 'POST', '/api/sync?tab=one', { pag: 'x' });
});

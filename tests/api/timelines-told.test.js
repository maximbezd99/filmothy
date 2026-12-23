// What an assistant is told of a timeline, and what it's told when something of it can't be done.
const { test } = require('node:test');
const { setup, file, assert } = require('./helpers'), { wav } = require('../lib/media');
const t = setup({ name: 'Cuts' });
const get = (timeline, more) => t.mcp('get_timeline', { timeline, ...more });
const make = async (args) => t.number(await t.mcp('create_timeline', args));

test('a part of it says the gaps whole, and never that a track is empty when it isn’t', async () => {
  const pic = (await t.upload(file('still.jpg'))).n;
  const at = (start) => ({ op: 'add_clip', item: pic, start, duration: 2 });
  const cut = await make({ name: 'Long', ops: [0, 2, 10, 12].map(at), background: '#102030' });
  assert.match(await get(cut), /revision 1, background #102030\./);
  const between = await get(cut, { from: 5, to: 7 });
  assert.match(between, /only from 5 to 7 s/); assert.match(between, /V1 \(video\), place 0: gap 4–10 s \(4 clips in all\)/);
  assert.match(between, /Look: black from 4 to 10 s/);
  assert.match(await get(cut, { from: 3, to: 5 }), /V1#2 .* 2–4 s; gap 4–10 s\n/);
  assert.match(await get(cut, { from: 9, to: 11 }), /: gap 4–10 s; V1#3 /);
  assert.match(await get(cut, { from: 11 }), /: V1#3 [^;]*; V1#4 [^;]*\n/);
  assert.match(await get(cut, { from: 40 }), /nothing after 14 s \(4 clips in all\)/);
  assert.match(await get(cut), /A1 \(audio\), place 1: empty/);
});

test('a sound that was just added is as long as it is', async () => {
  const sounds = await Promise.all([5, 7].map(async (s) => (await t.upload(wav(s), `name=tone${s}.wav`)).n));
  const cut = await make({ name: 'Heard', ops: sounds.map((item) => ({ op: 'add_clip', item })) });
  assert.match(await get(cut), /A1#1 .* 0–5 s; A1#2 .* 5–12 s/);
});

test('a clip of something in the trash says what it was, and how to have it back', async () => {
  const pic = t.number(await t.mcp('add_media', { files: [{ src: `data:image/png;base64,${file('tall.png').toString('base64')}`, caption: 'Plate' }] }));
  const cut = await make({ name: 'Missing', ops: [{ op: 'add_clip', item: pic }] });
  await t.edit({ op: 'delete', items: [pic] });
  const said = await get(cut);
  assert.match(said, new RegExp(`missing #${pic} "Plate"`));
  assert.match(said, new RegExp(`its item #${pic} is in the trash \\(edit_board: \\{"op":"restore","items":\\[${pic}\\]\\}`));
  await t.mcpRefused(new RegExp(`edit 1 \\(add_clip\\): #${pic} "Plate" was deleted \\(it's in the trash`), 'edit_timeline',
    { timeline: cut, ops: [{ op: 'add_clip', item: pic }] });
  await t.edit({ op: 'restore', items: [pic] });
  assert.doesNotMatch(await get(cut), /missing|trash/);
});

test('one that can’t be made leaves nothing, not even in the trash', async () => {
  const before = await t.get('/items?limit=1'), trash = async () => (await t.get('/trash')).length;
  const had = await trash();
  await t.mcpRefused(/edit 1 \(add_clip\): there's no track "Nope".*Nothing was changed/, 'create_timeline',
    { name: 'Broken', ops: [{ op: 'add_clip', item: 1, track: 'Nope' }] });
  assert.deepEqual(require('fs').readdirSync(t.folder('Cuts', 'timelines')).filter((f) => /broken/.test(f)), []);
  assert.equal(await trash(), had); assert.equal((await t.get('/items?limit=1')).total, before.total);
});

test('a dry run changes nothing, its revision neither; a render says the timeline’s id', async () => {
  const cut = await make({ name: 'Tried', ops: [{ op: 'add_clip', item: 1, duration: 20 }] });
  const dry = await t.mcp('edit_timeline', { timeline: cut, dry_run: true, ops: [{ op: 'add_clip', item: 1 }] });
  assert.match(dry, /Nothing was kept/); assert.match(dry, /revision 1\./); assert.match(await get(cut), /20 s long, revision 1\./);
  await t.mcpRefused(/say the exact size instead \(`size` "2000x1000"/, 'create_timeline', { aspect: '2:1' });
  const r = await t.post(`/timelines/${cut}/render`, { width: 1920 });
  assert.equal(r.timeline, (await t.item(cut)).id);
  const stopped = await t.mcp('check_render', { render: r.id, stop: true });
  assert.match(stopped, /^Render \w+ is (stopped|done)/); assert.doesNotMatch(stopped, /stopped: stopped/);
});

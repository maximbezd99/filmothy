// Keyframes: the server reads H.264 videos and keeps stills where the picture changes;
// the first that isn't blank is the video's poster. Videos it can't read are left to the browser.
const { test } = require('node:test'), { setup, file, mp4, wait, assert } = require('./helpers');
const t = setup({ name: 'frames' });

const looked = t.looked;

// shots.mp4: H.264 High with B-frames, 3 s: black (0.5 s), a moving test card, colour bars from 2 s.
// (After a cut the sharpest of the next few frames is taken: here the card at 0.75 s.)
let shots;
test('an H.264 video: its keyframes, and the first that isn’t black as its poster', async () => {
  const added = await t.upload(file('shots.mp4'), 'name=shots.mp4&x=0&y=0&caption=Shots');
  assert.deepEqual([added.kind, added.iw, added.ih], ['video', 320, 180]);
  shots = await looked(added.id);
  assert.deepEqual(shots.frames.map((f) => f.t), [0, 0.75, 2]);
  assert.equal(shots.poster, shots.frames[1].file);
  for (const f of shots.frames) {
    const r = await t.call('GET', '/files/' + f.file);
    assert.equal(r.headers.get('content-type'), 'image/jpeg');
    assert.deepEqual([...r.body.subarray(0, 2)], [0xff, 0xd8]);
  }
  const small = await t.call('GET', `/files/${shots.poster}?w=480`);
  assert.equal(small.status, 200);
});

test('the board leaves the list out (the browser only needs the poster)', async () => {
  const it = (await t.get('/api/board')).items.find((i) => i.id === shots.id);
  assert.equal(it.poster, shots.poster);
  assert.equal(it.frames, undefined);
});

test('the same video on another page has them too', async () => {
  await t.post('/api/pages', { name: 'Other' });
  const copy = await t.post(`/api/items/${shots.id}/show`, { page: 'Other' });
  const it = await t.item(copy.id);
  assert.deepEqual([it.frames, it.poster], [shots.frames, shots.poster]);
});

test('a video it can’t read gets none, and takes the still a browser sends', async () => {
  const v = await looked((await t.upload(mp4(), 'name=headers-only.mp4')).id);   // (no pictures in it)
  assert.deepEqual([v.frames, v.poster], [[], undefined]);
  assert.equal((await t.post(`/api/items/${v.id}/poster`, file('still.jpg'))).poster, `.posters/${v.id}.jpg`);
  assert.deepEqual((await t.get('/api/board')).items.find((i) => i.id === v.id).frames, []);
});

test('a still a browser sends doesn’t replace the server’s', async () => {
  const it = await t.post(`/api/items/${shots.id}/poster`, file('still.jpg'));
  assert.equal(it.poster, shots.poster);
});

test('MCP: get_item says when the picture changes, view_images shows those stills', async () => {
  const it = await t.mcp('get_item', { id: shots.id });
  assert.deepEqual(it.keyframes, [0, 0.75, 2]);
  const seen = (await t.tool('view_images', { ids: [shots.id] })).content;
  assert.match(seen[0].text, /^Video .* 3\.0s, caption: "Shots": its 3 keyframes$/);
  assert.deepEqual(seen.filter((c) => c.type === 'text').slice(1).map((c) => c.text), ['0.00', '0.75', '2.00'].map((s) => `${shots.id} at ${s}s`));
  assert.equal(seen.filter((c) => c.type === 'image').length, 3);
  const two = (await t.tool('view_images', { ids: [shots.id], limit: 2 })).content;
  assert.match(two[0].text, /2 of its 3 keyframes/);
  assert.deepEqual(two.filter((c) => c.type === 'text').slice(1).map((c) => c.text), [`${shots.id} at 0.00s`, `${shots.id} at 2.00s`]);
  // Listed, not asked for by id: one still, the poster.
  const listed = (await t.tool('view_images', {})).content;
  assert.ok(listed.some((c) => c.type === 'text' && c.text.startsWith(`Still from video ${shots.id}`)));
});

test('a video added straight into the folder gets them too', async () => {
  const fs = require('fs');
  fs.writeFileSync(t.folder('frames', 'dropped.mp4'), file('shots.mp4'));
  let id;
  for (let i = 0; i < 100 && !id; i++) {
    await t.post('/api/sync');
    id = (await t.get('/api/board')).items.find((x) => x.file === 'videos/dropped.mp4')?.id;
    if (!id) await wait(50);
  }
  assert.ok(id, 'found in the folder');
  assert.equal((await looked(id)).frames.length, 3);
});

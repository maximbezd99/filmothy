const { test } = require('node:test'), { setup, file, mp4, wait, assert } = require('./helpers');
const t = setup({ name: 'frames' });

const looked = t.looked;

// shots.mp4: black for 0.5 s, a moving test card, colour bars from 2 s.
// After a cut the sharpest of the next few frames is taken: here the card at 0.75 s.
let shots;
test('an H.264 video: its keyframes, and the first that isn’t black as its poster', async () => {
  const added = await t.upload(file('shots.mp4'), 'name=shots.mp4&x=0&y=0&caption=Shots');
  assert.deepEqual([added.kind, added.iw, added.ih], ['video', 320, 180]);
  shots = await looked(added.id);
  assert.deepEqual(shots.frames.map((f) => f.t), [0, 0.75, 2]);
  assert.equal(shots.poster, shots.frames[1].file);
  for (const f of shots.frames) {
    const r = await t.call('GET', t.fileUrl(f.file));
    assert.equal(r.headers.get('content-type'), 'image/jpeg');
    assert.deepEqual([...r.body.subarray(0, 2)], [0xff, 0xd8]);
  }
  const small = await t.call('GET', t.fileUrl(shots.poster) + '?w=480');
  assert.equal(small.status, 200);
});

test('the board leaves the list out (the browser only needs the poster)', async () => {
  const it = (await t.get('')).items.find((i) => i.id === shots.id);
  assert.equal(it.poster, shots.poster);
  assert.equal(it.frames, undefined);
});

test('the same video on another page has them too', async () => {
  await t.post('/pages', { name: 'Other' });
  const copy = await t.post(`/items/${shots.id}/show`, { page: 'Other' });
  const it = await t.item(copy.id);
  assert.deepEqual([it.frames, it.poster], [shots.frames, shots.poster]);
});

test('a video it can’t read gets none, and takes the still a browser sends', async () => {
  const v = await looked((await t.upload(mp4(), 'name=headers-only.mp4')).id);
  assert.deepEqual([v.frames, v.poster], [[], undefined]);
  assert.equal((await t.post(`/items/${v.id}/poster`, file('still.jpg'))).poster, `.posters/${v.id}.jpg`);
  assert.deepEqual((await t.get('')).items.find((i) => i.id === v.id).frames, []);
});

test('a still a browser sends doesn’t replace the server’s', async () => {
  const it = await t.post(`/items/${shots.id}/poster`, file('still.jpg'));
  assert.equal(it.poster, shots.poster);
});

test('MCP: get_items says when the picture changes, view_images shows those stills', async () => {
  const { n } = await t.item(shots.id);
  assert.match(await t.mcp('get_items', { items: [n] }), /picture changes at 0, 0\.75, 2 s/);
  const seen = (await t.tool('view_images', { items: [n] })).content;
  assert.match(seen[0].text, new RegExp(`^#${n} video .*"Shots".*\nIts keyframes, left to right then down, at 0, 0\\.75, 2 s$`));
  assert.deepEqual(seen.map((c) => c.type), ['text', 'image']);
  assert.match(await t.mcp('view_images', {}), new RegExp(`#${n} "Shots"`));
});

test('MCP: a video at moments of one’s choice', async () => {
  const { n } = await t.item(shots.id);
  const seen = (await t.tool('view_images', { items: [n], times: [0.2, 1, 2.2] })).content;
  assert.match(seen[0].text, new RegExp(`^#${n} video .*"Shots".*\nAt 0\\.2, 1, 2\\.2 s, left to right then down$`));
  assert.deepEqual(seen.map((c) => c.type), ['text', 'image']);
  await t.mcpRefused(/is [\d.]+ s long: `times` are up to 48 moments in it/, 'view_images', { items: [n], times: [90] });
  await t.mcpRefused(/`times` is for one video/, 'view_images', { items: [n, n], times: [1] });
});

test('a video added straight into the folder gets them too', async () => {
  const fs = require('fs');
  fs.writeFileSync(t.folder('frames', 'dropped.mp4'), file('shots.mp4'));
  let id;
  for (let i = 0; i < 100 && !id; i++) {
    await t.sync();
    id = (await t.get('')).items.find((x) => x.file === 'videos/dropped.mp4')?.id;
    if (!id) await wait(50);
  }
  assert.ok(id, 'found in the folder');
  assert.equal((await looked(id)).frames.length, 3);
});

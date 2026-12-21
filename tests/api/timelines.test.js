// Timelines: video edits made of what's on the board, over the API and MCP. And sounds,
// which are items too. What's rendered is checked closely in evals/timeline.rs; here it's
// that every way in works, says what it did, and refuses clearly.
const { test } = require('node:test'), fs = require('fs');
const { setup, file, png, wait, assert } = require('./helpers');
const t = setup({ name: 'Cuts' });
let video, still, words, sound, tl;

// A sound: `secs` of a tone, as a WAV.
function wav(secs, hz = 440) {
  const n = Math.round(secs * 8000), b = Buffer.alloc(44 + n * 2);
  b.write('RIFF', 0); b.writeUInt32LE(36 + n * 2, 4); b.write('WAVEfmt ', 8); b.writeUInt32LE(16, 16); b.writeUInt16LE(1, 20); b.writeUInt16LE(1, 22);
  b.writeUInt32LE(8000, 24); b.writeUInt32LE(16000, 28); b.writeUInt16LE(2, 32); b.writeUInt16LE(16, 34); b.write('data', 36); b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(Math.sin((2 * Math.PI * hz * i) / 8000) * 12000), 44 + i * 2);
  return b;
}
const heard = async (id) => {
  for (let i = 0; i < 200; i++) { const it = await t.item(id); if (it.seconds && it.wave) return it; await wait(50); }
  assert.fail(`${id} wasn't listened to`);
};
const edit = (ops, rev) => t.post(`/api/timelines/${tl}/edit`, { ops, rev });

test('a sound is an item, with its length and shape', async () => {
  sound = (await t.upload(wav(2), 'name=tone.wav')).id;
  const it = await heard(sound);
  assert.deepEqual([it.kind, it.h, Math.round(it.seconds)], ['audio', 88, 2]);
  assert.equal(it.wave.length, 96);
  assert.ok(fs.existsSync(t.folder('Cuts', 'audio', 'tone.wav')));
});

test('a timeline, made with its clips at once', async () => {
  video = (await t.upload(file('clip.mp4'), 'name=clip.mp4')).id;
  await t.looked(video);
  still = (await t.upload(png(64, 64, 200), 'name=sq.png')).id;
  words = (await t.text('The end')).id;
  const made = await t.post('/api/timelines', { name: 'Promo', aspect: '9:16', fps: 25, ops: [
    { op: 'add_clip', item: video },
    { op: 'add_clip', item: still, duration: 1 },
    { op: 'add_clip', item: words, track: 'new', start: 0.4, duration: 2 },
    { op: 'add_clip', item: sound, track: 'A1' },
  ] });
  tl = made.id;
  assert.deepEqual([made.kind, made.caption, made.timeline.width, made.timeline.height, made.timeline.fps, made.timeline.duration], ['timeline', 'Promo', 1080, 1920, 25, 4]);
  const v = await t.get('/api/timelines/' + tl);
  assert.deepEqual(v.timeline.tracks.map((x) => `${x.name}:${x.kind}:${x.clips.length}`), ['V2:video:1', 'V1:video:2', 'A1:audio:1']);
  assert.deepEqual(v.clips.map((c) => [c.name, c.start, c.end]), [['The end', 0.4, 2.4], ['clip', 0, 3], ['sq', 3, 4], ['tone', 0, 2]]);
  assert.match(v.summary, /V2 \(video\).*The end/s);
  assert.ok(fs.readFileSync(t.folder('Cuts', 'timelines', 'promo.json'), 'utf8').includes('"tracks"'));
  assert.deepEqual((await t.get('/api/timelines')).timelines.map((x) => [x.name, x.clips]), [['Promo', 4]]);
});

test('a timeline of an exact size, given as the MCP tool takes it', async () => {
  const made = await t.post('/api/timelines', { name: 'Small', size: '848x480', fps: 24 });
  assert.deepEqual([made.timeline.width, made.timeline.height, made.timeline.fps], [848, 480, 24]);
  const bad = await t.call('POST', '/api/timelines', { size: '848 by 480' });
  assert.equal(bad.status, 400); assert.match(bad.body.error, /isn't like 1920x1080/);
  await t.delete('/api/items/' + made.id);
});

test('edits: all or none, saying what they did, at the revision asked for', async () => {
  const before = (await t.get('/api/timelines/' + tl)).timeline;
  // overlapping refused, naming what's in the way and how else to put it
  await t.refused(400, /edit 2 \(add_clip\).*overlap c1.*overwrite.*insert.*Nothing was changed/s, 'POST', `/api/timelines/${tl}/edit`, { ops: [
    { op: 'update_track', track: 'V2', name: 'Titles' }, { op: 'add_clip', item: still, track: 'V1', start: 1 }] });
  assert.equal((await t.get('/api/timelines/' + tl)).timeline.rev, before.rev);
  await t.refused(412, /changed/, 'POST', `/api/timelines/${tl}/edit`, { ops: [{ op: 'remove_track', track: 'V2' }], rev: before.rev - 1 });
  await t.refused(400, /edit 1/, 'POST', `/api/timelines/${tl}/edit`, { ops: [{ op: 'fly' }] });
  await t.refused(400, /no item/, 'POST', `/api/timelines/${tl}/edit`, { ops: [{ op: 'add_clip', item: 'nope' }] });
  await t.refused(400, /can't be a clip/, 'POST', `/api/timelines/${tl}/edit`, { ops: [{ op: 'add_clip', item: tl }] });
  // insert moves what follows; split makes two; ripple closes the gap
  const out = await edit([
    { op: 'add_clip', item: still, track: 'V1', start: 3, duration: 1, mode: 'insert' },
    { op: 'split_clip', clip: (await t.get('/api/timelines/' + tl)).clips.find((c) => c.name === 'clip').id, at: 1 },
  ], before.rev);
  assert.equal(out.did.length, 2);
  assert.equal(out.timeline.rev, before.rev + 1);
  const v1 = () => t.get('/api/timelines/' + tl).then((v) => v.clips.filter((c) => c.track_name === 'V1').map((c) => [c.name, c.start, c.end, c.from]));
  assert.deepEqual(await v1(), [['clip', 0, 1, 0], ['clip', 1, 3, 1], ['sq', 3, 4, 0], ['sq', 4, 5, 0]]);
  await edit([{ op: 'remove_clip', clip: (await t.get('/api/timelines/' + tl)).clips.find((c) => c.name === 'sq').id, ripple: true }]);
  assert.deepEqual(await v1(), [['clip', 0, 1, 0], ['clip', 1, 3, 1], ['sq', 3, 4, 0]]);
  // overwrite cuts away what it covers
  await edit([{ op: 'add_clip', item: still, track: 'V1', start: 0.6, duration: 1, mode: 'overwrite' }]);
  assert.deepEqual(await v1(), [['clip', 0, 0.6, 0], ['sq', 0.6, 1.6, 0], ['clip', 1.6, 3, 1.6], ['sq', 3, 4, 0]]);
  // a whole timeline put back (undo), checked like edits
  const now = (await t.get('/api/timelines/' + tl)).timeline;
  const back = await t.put('/api/timelines/' + tl, { timeline: before, rev: now.rev });
  assert.equal(back.timeline.rev, now.rev + 1);
  assert.deepEqual(back.timeline.tracks.map((x) => x.clips.length), before.tracks.map((x) => x.clips.length));
  const bad = structuredClone(before); bad.tracks[1].clips[1].start = 1;
  await t.refused(400, /overlap/, 'PUT', '/api/timelines/' + tl, { timeline: bad });
});

test('looking at it and listening to it', async () => {
  const one = await t.call('GET', `/api/timelines/${tl}/frame?t=1&width=270`);
  assert.deepEqual([one.status, one.headers.get('content-type'), one.body[0], one.body[1]], [200, 'image/jpeg', 0xff, 0xd8]);
  const sheet = await t.call('GET', `/api/timelines/${tl}/frames?count=4&width=128`);
  assert.equal(sheet.status, 200);
  assert.deepEqual(sheet.headers.get('x-times').split(',').map(Number).length, 4);
  const past = await t.call('GET', `/api/timelines/${tl}/frame?t=99`);
  assert.match(decodeURIComponent(past.headers.get('x-warnings') || ''), /past the end|end/);
  const lv = await t.get(`/api/timelines/${tl}/levels?step=0.5`);
  assert.ok(lv.levels[0].rms_db > -40 && lv.peak_db < 0, JSON.stringify(lv.levels[0]));
  assert.ok(lv.levels.at(-1).rms_db < -60, 'silent after the tone');
  await t.refused(400, /./, 'GET', `/api/timelines/${tl}/frame?t=-1`);
});

test('played as it\'s made: its pictures and its sound, in pieces a Media Source takes', async () => {
  // (fragmented MP4: a header, then fragments; ffprobe reads what the pieces make)
  const box = (b, name) => b.indexOf(Buffer.from(name)) >= 0;
  const v = await t.call('GET', `/api/timelines/${tl}/live?part=video&t=0.5&width=320`);
  assert.equal(v.status, 200);
  assert.match(v.headers.get('content-type'), /^video\/mp4; codecs="avc1\./);
  assert.ok(box(v.body, 'ftyp') && box(v.body, 'moov') && box(v.body, 'moof') && box(v.body, 'mdat'), 'fragmented');
  const a = await t.call('GET', `/api/timelines/${tl}/live?part=audio`);
  assert.deepEqual([a.status, a.headers.get('content-type')], [200, 'audio/mp4; codecs="mp4a.40.2"']);
  assert.ok(box(a.body, 'moof'), 'fragmented');
  await t.refused(400, /part/, 'GET', `/api/timelines/${tl}/live?part=both`);
  await t.refused(400, /end/, 'GET', `/api/timelines/${tl}/live?part=video&t=999`);
});

test('rendering: a part to look at, or all of it onto the board', async () => {
  const done = async (r) => { for (let i = 0; i < 300 && r.status === 'running'; i++) { await wait(100); r = await t.get('/api/renders/' + r.id); } return r; };
  const part = await done(await t.post(`/api/timelines/${tl}/render`, { from: 1, to: 2, width: 270 }));
  assert.deepEqual([part.status, part.width, part.seconds, part.item], ['done', 270, 1, undefined]);
  const got = await t.call('GET', part.url);
  assert.deepEqual([got.status, got.headers.get('content-type')], [200, 'video/mp4']);
  const all = await done(await t.post(`/api/timelines/${tl}/render`, { width: 360 }));
  assert.equal(all.status, 'done', all.error);
  const it = await t.item(all.item);
  assert.deepEqual([it.kind, it.caption], ['video', 'Promo']);
  await t.refused(404, /./, 'GET', '/api/renders/nope');
  await t.refused(400, /within the timeline \(0 to 4/, 'POST', `/api/timelines/${tl}/render`, { from: 50 });
});

test('a clip whose item is gone is said, and left out', async () => {
  await t.delete('/api/items/' + still);
  const v = await t.get('/api/timelines/' + tl);
  assert.ok(v.warnings.some((w) => /isn't on the board/.test(w)), v.warnings.join());
  assert.ok(v.clips.some((c) => c.missing));
  const f = await t.call('GET', `/api/timelines/${tl}/frame?t=3.5&width=128`);
  assert.equal(f.status, 200);
});

test('over MCP', async () => {
  const made = await t.mcp('create_timeline', { name: 'Reel', size: '640x360', ops: [{ op: 'add_clip', item: video }, { op: 'add_clip', item: words, track: 'new', duration: 1 }] });
  assert.match(made.summary, /Reel|V1/);
  await t.mcpRefused(/edit 1 \(add_clip\).*overlap/s, 'edit_timeline', { id: made.id, ops: [{ op: 'add_clip', item: video, track: 'V1', start: 0 }] });
  await t.mcpRefused(/a sound can't go on a video track: put it on an audio track \(A1\)/, 'edit_timeline', { id: made.id, ops: [{ op: 'add_clip', item: sound, track: 'V1' }] });
  await t.mcpRefused(/edit 1 \(nope\) can't be read/, 'edit_timeline', { id: made.id, ops: [{ op: 'nope' }] });
  const e = await t.mcp('edit_timeline', { id: made.id, rev: made.rev, ops: [{ op: 'add_clip', item: sound }, { op: 'update_track', track: 'A1', volume: 0.5 }] });
  assert.equal(e.did.length, 2);
  const g = await t.tool('get_timeline', { id: made.id });
  assert.match(g.content[0].text, /A1/);
  assert.ok(JSON.parse(g.content[1].text).timeline.tracks);
  assert.equal((await t.mcp('get_timeline', {})).timelines.length, 2);
  for (const args of [{ t: 0.5 }, { count: 3, width: 160 }, { times: [0, 2] }]) {
    const v = await t.tool('view_timeline', { id: made.id, ...args });
    assert.ok(!v.isError, v.content[0].text);
    assert.deepEqual(v.content.map((c) => c.type), ['text', 'image']);
  }
  assert.ok((await t.mcp('timeline_levels', { id: made.id })).levels_db.length > 2);
  const r = await t.mcp('render_timeline', { id: made.id, from: 0, to: 1, width: 320, wait: 60 });
  assert.equal(r.status, 'done', r.error);
  assert.equal((await t.mcp('check_render', { id: r.id })).status, 'done');
});

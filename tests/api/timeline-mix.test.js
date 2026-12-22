// A timeline's sound is every playing track's, added together: two video tracks whose clips play
// different tones are both heard, each at its clip's and its track's volume; a muted track isn't,
// nor one left out by another playing alone; a hidden one still is. Checked in what the preview
// plays (GET .../live?part=audio) and in the rendered video, by how strong each tone is in them.
const { test } = require('node:test'), fs = require('fs'), path = require('path'), { execFileSync } = require('child_process');
const { setup, wait, assert } = require('./helpers');
const t = setup({ name: 'Mix' });
const FF = path.join(process.env.MOODBOARD_FFMPEG_DIR || '/usr/bin', 'ffmpeg');
const LOW = 440, HIGH = 1000, FULL = 0.125;   // (lavfi's sine is at 1/8 of full scale)
let tl, top, bottom;

// A small video of a test pattern, with a tone of `hz` (4 s).
function toned(hz) {
  const out = path.join(t.tmp, `tone${hz}.mp4`);
  execFileSync(FF, ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc=size=320x180:rate=25:duration=4', '-f', 'lavfi', '-i', `sine=f=${hz}:duration=4:sample_rate=48000`,
    '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '128k', '-shortest', out]);
  return fs.readFileSync(out);
}

// What some MP4 (a stream's pieces, or a video) sounds like: mono samples at 48 kHz.
function pcm(mp4) {
  const raw = execFileSync(FF, ['-v', 'error', '-i', 'pipe:0', '-vn', '-ac', '1', '-ar', '48000', '-f', 'f32le', 'pipe:1'], { input: mp4, maxBuffer: 1 << 28 });
  return new Float32Array(raw.buffer, raw.byteOffset, raw.length / 4);
}

// How strong a tone of `hz` is in `x` (its amplitude, Goertzel), from `a` s to `b` s.
function strength(x, hz, a = 1, b = 2.5) {
  const n0 = Math.round(a * 48000), n = Math.round((b - a) * 48000), k = 2 * Math.cos((2 * Math.PI * hz) / 48000);
  let s1 = 0, s2 = 0;
  for (let i = 0; i < n; i++) { const s = x[n0 + i] + k * s1 - s2; s2 = s1; s1 = s; }
  return (2 * Math.sqrt(Math.max(0, s1 * s1 + s2 * s2 - k * s1 * s2))) / n;
}

// The tones heard in the preview's sound, as a share of a tone at full volume.
async function heard() {
  const r = await t.call('GET', `/api/timelines/${tl}/live?part=audio&t=0`);
  assert.equal(r.status, 200);
  const x = pcm(r.body), round = (v) => Math.round((v / FULL) * 100) / 100;
  return { low: round(strength(x, LOW)), high: round(strength(x, HIGH)) };
}

const near = (got, want, what) => {
  for (const k of ['low', 'high']) assert.ok(Math.abs(got[k] - want[k]) <= 0.08, `${what}: ${k} tone at ${got[k]}, not ${want[k]} (${JSON.stringify(got)})`);
};
const edit = (ops) => t.post(`/api/timelines/${tl}/edit`, { ops });

test('two video tracks: both their sounds are heard, added together', async () => {
  const a = (await t.upload(toned(LOW), 'name=low.mp4')).id, b = (await t.upload(toned(HIGH), 'name=high.mp4')).id;
  await t.looked(a); await t.looked(b);
  const made = await t.post('/api/timelines', { name: 'Two', size: '320x180', fps: 25, ops: [
    { op: 'add_clip', item: a, track: 'V1', start: 0, duration: 3 },
    { op: 'add_clip', item: b, track: 'new', start: 0, duration: 3 },
  ] });
  tl = made.id;
  const tracks = made.timeline.tracks.filter((x) => x.kind === 'video');
  assert.equal(tracks.length, 2);
  [top, bottom] = tracks;   // (the top one, seen in front, has the high tone)
  assert.equal(top.clips.length, 1); assert.equal(bottom.clips.length, 1);
  near(await heard(), { low: 1, high: 1 }, 'both');
});

test('each at its clip\'s volume and its track\'s', async () => {
  await edit([{ op: 'update_clip', clip: top.clips[0].id, volume: 0.5 }]);
  near(await heard(), { low: 1, high: 0.5 }, 'the top clip at half');
  await edit([{ op: 'update_track', track: bottom.id, volume: 0.5 }]);
  near(await heard(), { low: 0.5, high: 0.5 }, 'and the bottom track at half');
  await edit([{ op: 'update_clip', clip: top.clips[0].id, volume: 1 }, { op: 'update_track', track: bottom.id, volume: 1 }]);
  near(await heard(), { low: 1, high: 1 }, 'back as they were');
});

test('muted, left out by a solo, or hidden', async () => {
  await edit([{ op: 'update_track', track: top.id, muted: true }]);
  near(await heard(), { low: 1, high: 0 }, 'the top track muted');
  await edit([{ op: 'update_track', track: top.id, muted: false }, { op: 'update_track', track: bottom.id, muted: true }]);
  near(await heard(), { low: 0, high: 1 }, 'the bottom track muted');
  await edit([{ op: 'update_track', track: bottom.id, muted: false }, { op: 'update_track', track: bottom.id, solo: true }]);
  near(await heard(), { low: 1, high: 0 }, 'the bottom track alone');
  await edit([{ op: 'update_track', track: bottom.id, solo: false }, { op: 'update_track', track: top.id, hidden: true }]);
  near(await heard(), { low: 1, high: 1 }, 'the top track hidden (its sound still heard)');
  await edit([{ op: 'update_track', track: top.id, hidden: false }]);
});

test('the rendered video sounds the same: both tones', async () => {
  let r = await t.post(`/api/timelines/${tl}/render`, { from: 0, to: 3, width: 320 });
  for (let i = 0; i < 300 && r.status === 'running'; i++) { await wait(100); r = await t.get('/api/renders/' + r.id); }
  assert.equal(r.status, 'done', JSON.stringify(r));
  const video = await t.call('GET', r.url);
  assert.equal(video.status, 200);
  const x = pcm(video.body);
  for (const hz of [LOW, HIGH]) {
    const s = strength(x, hz) / FULL;
    assert.ok(Math.abs(s - 1) <= 0.08, `rendered: the ${hz} Hz tone at ${s.toFixed(2)}`);
  }
});

test('the preview\'s sound is its mix, nothing else', async () => {
  await t.refused(400, /part is `video` or `audio`/, 'GET', `/api/timelines/${tl}/live?part=stem&track=${top.id}`);
});

test('two loud tracks together are turned down, not cut off', async () => {
  const loud = path.join(t.tmp, 'loud.wav');
  execFileSync(FF, ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'sine=f=440:duration=3:sample_rate=48000', '-af', 'volume=7', '-c:a', 'pcm_s16le', loud]);
  const id = (await t.upload(fs.readFileSync(loud), 'name=loud.wav')).id;
  for (let i = 0; i < 200 && !(await t.item(id)).seconds; i++) await wait(50);
  const made = await t.post('/api/timelines', { name: 'Loud', size: '320x180', fps: 25, ops: [
    { op: 'add_clip', item: id, track: 'A1', start: 0, duration: 3 },
    { op: 'add_track', kind: 'audio' }, { op: 'add_clip', item: id, track: 'A2', start: 0, duration: 3 },
  ] });
  const r = await t.call('GET', `/api/timelines/${made.id}/live?part=audio&t=0`);
  // (both channels as they are: made mono, they'd be added up)
  const raw = execFileSync(FF, ['-v', 'error', '-i', 'pipe:0', '-ac', '2', '-ar', '48000', '-f', 'f32le', 'pipe:1'], { input: r.body, maxBuffer: 1 << 28 });
  const x = new Float32Array(raw.buffer, raw.byteOffset, raw.length / 4).subarray(96000, 240000);
  let peak = 0, flat = 0;
  for (let i = 0; i < x.length; i++) { const a = Math.abs(x[i]); peak = Math.max(peak, a); if (a > 0.999) flat++; }
  assert.ok(peak < 1.0 && peak > 0.85, `its loudest at ${peak.toFixed(3)}: under full scale, near it`);
  assert.equal(flat, 0, 'no tops cut off');
  // (still a clean tone: the 440 Hz as strong as the loudest allows)
  const left = x.filter((_, i) => i % 2 === 0);
  assert.ok(strength(left, 440, 0, 1) > 0.8, 'still the tone');
  const lv = await t.get(`/api/timelines/${made.id}/levels`);
  assert.ok(lv.warnings.some((w) => /turned down there/.test(w)), JSON.stringify(lv.warnings));
});

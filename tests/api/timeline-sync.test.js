// The preview's sound is where it says it is on the timeline, from wherever it's asked for: its
// beeps, at each whole second of the video, are heard at the whole seconds the clips put them at.
const { test } = require('node:test'), fs = require('fs'), path = require('path'), { execFileSync } = require('child_process');
const { setup, wait, assert } = require('./helpers');
const t = setup({ name: 'Sync' });
const FF = path.join(process.env.MOODBOARD_FFMPEG_DIR || '/usr/bin', 'ffmpeg');

// A video with a 1 kHz beep for 0.1 s from each whole second (64 s), cut into four clips, each
// from a whole second: its beeps stay on the timeline's whole seconds.
let tl;
test('the sound, from anywhere: each beep where it is on the timeline, to the sample, whole from its first', async () => {
  const out = path.join(t.tmp, 'beeps.mp4');
  execFileSync(FF, ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'color=c=black:size=320x180:rate=25:duration=64', '-f', 'lavfi', '-i', "aevalsrc='0.5*sin(2*PI*1000*t)*lt(mod(t\\,1)\\,0.1)':s=48000:d=64",
    '-c:v', 'libx264', '-preset', 'ultrafast', '-g', '25', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '128k', '-shortest', out]);
  const id = (await t.upload(fs.readFileSync(out), 'name=beeps.mp4')).id;
  for (let i = 0; i < 300 && !(await t.item(id)).seconds; i++) await wait(50);
  tl = (await t.post('/api/timelines', { name: 'S', size: '320x180', fps: 25, ops: [
    { op: 'add_clip', item: id, track: 'V1', start: 0, from: 0, duration: 16 },
    { op: 'add_clip', item: id, track: 'V1', start: 16, from: 30, duration: 16 },
    { op: 'add_clip', item: id, track: 'V1', start: 32, from: 5, duration: 16 },
    { op: 'add_clip', item: id, track: 'V1', start: 48, from: 40, duration: 16 }] })).id;
  // (from the start, part way into a clip, just before a cut, on a beep, at a clip's first frame)
  for (const at of [0, 0.52, 7.36, 22.6, 30, 31.96, 36.52, 47.96, 48]) {
    const ac = new AbortController(), r = await fetch(`${t.base}/api/timelines/${tl}/live?part=audio&t=${at}`, { signal: ac.signal });
    assert.equal(r.status, 200);
    const rd = r.body.getReader();
    let b = Buffer.alloc(0);
    while (b.length < 70000) { const { done, value } = await rd.read(); if (done) break; b = Buffer.concat([b, value]); }
    ac.abort();
    // (as a page plays it: its samples from the moment it says it starts, the encoder's lead-in and all)
    const start = parseFloat(r.headers.get('x-start'));
    // (on the timeline's grid of whole AAC frames, so that any two of its streams' frames fall in
    // the same places: a player going from one to the other then can't lay part of one frame over
    // another; and starting before the moment asked for, its lead-in and all)
    const frames = start * 48000 / 1024;
    assert.ok(Math.abs(frames - Math.round(frames)) < 1e-3, `from ${at}: starts at ${start}, off the grid of AAC frames`);
    assert.ok(start <= at - 1024 / 48000 + 1e-6 && start > at - 3 * 1024 / 48000, `from ${at}: starts at ${start}`);
    const raw = execFileSync(FF, ['-v', 'error', '-ignore_editlist', '1', '-i', 'pipe:0', '-ac', '1', '-f', 'f32le', 'pipe:1'], { input: b, maxBuffer: 1 << 26 });
    const x = new Float32Array(raw.buffer, raw.byteOffset, raw.length / 4);
    // each beep: where it's first loud (on the timeline), and how loud its first 5 ms are
    const beeps = [];
    for (let i = 480; i < x.length - 240; i++) {
      if (Math.abs(x[i]) < 0.15) continue;
      let quiet = true;
      for (let j = i - 480; j < i - 24 && quiet; j++) quiet = Math.abs(x[j]) < 0.05;
      if (!quiet) continue;
      beeps.push({ at: start + i / 48000, first: Math.max(...x.subarray(i, i + 240).map(Math.abs)) });
      i += 4800;
    }
    // (a beep cut short by where it's asked from isn't whole: not counted)
    const whole = beeps.filter((q) => q.at - at > 0.002);
    assert.ok(whole.length >= 2, `from ${at}: ${whole.length} beeps heard`);
    for (const q of whole) {
      const k = Math.round(q.at);
      assert.ok(Math.abs(q.at - k) < 0.0005, `from ${at}: a beep at ${q.at.toFixed(4)} s, not ${k}`);
      assert.ok(q.first > 0.4, `from ${at}: the beep at ${k} s comes in faint (${q.first.toFixed(2)} in its first 5 ms)`);
    }
  }
});

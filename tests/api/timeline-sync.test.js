const { test } = require('node:test');
const { setup, wait, assert } = require('./helpers'), { video, samples } = require('../lib/media');
const t = setup({ name: 'Sync' });

// Each clip is cut from a whole second, so the beeps stay on the timeline's whole seconds.
let tl;
test('the sound, from anywhere: each beep where it is on the timeline, to the sample, whole from its first', async () => {
  const beep = "aevalsrc='0.5*sin(2*PI*1000*t)*lt(mod(t\\,1)\\,0.1)':s=48000:d=64";
  const beeps = video('color=c=black:size=320x180:rate=25:duration=64', beep, ['-g', '25', '-b:a', '128k']);
  const id = (await t.upload(beeps, 'name=beeps.mp4')).id;
  for (let i = 0; i < 300 && !(await t.item(id)).seconds; i++) await wait(50);
  tl = (await t.post('/api/timelines', { name: 'S', size: '320x180', fps: 25, ops: [
    { op: 'add_clip', item: id, track: 'V1', start: 0, from: 0, duration: 16 },
    { op: 'add_clip', item: id, track: 'V1', start: 16, from: 30, duration: 16 },
    { op: 'add_clip', item: id, track: 'V1', start: 32, from: 5, duration: 16 },
    { op: 'add_clip', item: id, track: 'V1', start: 48, from: 40, duration: 16 }] })).id;
  // From the start, part way into a clip, just before a cut, on a beep, at a clip's first frame.
  for (const at of [0, 0.52, 7.36, 22.6, 30, 31.96, 36.52, 47.96, 48]) {
    const ac = new AbortController(), r = await fetch(`${t.base}/api/timelines/${tl}/live?part=audio&t=${at}`, { signal: ac.signal });
    assert.equal(r.status, 200);
    const rd = r.body.getReader();
    let b = Buffer.alloc(0), end = 0, fragments = 0;
    // 35 fragments of at least 0.1 s, mostly the head start, which is made at once. Not a byte count: near silence
    // takes few bytes, so enough of them would take many seconds more, made in real time.
    while (fragments < 35) {
      const { done, value } = await rd.read();
      if (done) break;
      b = Buffer.concat([b, value]);
      while (end + 8 <= b.length && end + b.readUInt32BE(end) <= b.length) {
        if (b.toString('latin1', end + 4, end + 8) === 'mdat') fragments++;
        end += b.readUInt32BE(end);
      }
    }
    ac.abort();
    b = b.subarray(0, end);
    const start = parseFloat(r.headers.get('x-start'));
    // On a grid of whole AAC frames, so that a player going from one stream to another can't lay
    // part of one frame over another.
    const frames = start * 48000 / 1024;
    assert.ok(Math.abs(frames - Math.round(frames)) < 1e-3, `from ${at}: starts at ${start}, off the grid of AAC frames`);
    assert.ok(start <= at - 1024 / 48000 + 1e-6 && start > at - 3 * 1024 / 48000, `from ${at}: starts at ${start}`);
    const x = samples(b, { args: ['-ignore_editlist', '1'] });
    const heard = [];
    for (let i = 480; i < x.length - 240; i++) {
      if (Math.abs(x[i]) < 0.15) continue;
      let quiet = true;
      for (let j = i - 480; j < i - 24 && quiet; j++) quiet = Math.abs(x[j]) < 0.05;
      if (!quiet) continue;
      heard.push({ at: start + i / 48000, first: Math.max(...x.subarray(i, i + 240).map(Math.abs)) });
      i += 4800;
    }
    // A beep that began before `at` isn't whole.
    const whole = heard.filter((q) => q.at - at > 0.002);
    assert.ok(whole.length >= 2, `from ${at}: ${whole.length} beeps heard`);
    for (const q of whole) {
      const k = Math.round(q.at);
      assert.ok(Math.abs(q.at - k) < 0.0005, `from ${at}: a beep at ${q.at.toFixed(4)} s, not ${k}`);
      assert.ok(q.first > 0.4, `from ${at}: the beep at ${k} s comes in faint (${q.first.toFixed(2)} in its first 5 ms)`);
    }
  }
});

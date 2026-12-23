// The preview's sound stays with its picture through cuts, a track muted and a jump. The same video
// played by the browser itself is the measure: whatever the measuring adds is in both.
const { api, errors, ok, run, wait } = require('./browser'), { video } = require('../lib/media');
const { median, uploadAll, open, focus, timeline } = require('./timeline-kit');

const SECS = 48;
const CLIP = 7;
const MUTE = 8;       // s on the timeline when the hum's muted
const JUMP = [17, 12];   // s: from, to

// A white flash and a beep at each whole second, or a quiet hum.
const made = (secs, hum) => (hum
  ? video(`color=c=gray:size=320x180:rate=25:duration=${secs}`, `aevalsrc='0.01*sin(2*PI*150*t)':s=48000:d=${secs}`, ['-g', '25', '-b:a', '128k'])
  : video(`color=c=black:size=320x180:rate=25:duration=${secs},drawbox=c=white:t=fill:enable='lt(mod(t\\,1)\\,0.2)'`,
    `aevalsrc='0.5*sin(2*PI*1000*t)*lt(mod(t\\,1)\\,0.1)':s=48000:d=${secs}`, ['-g', '25', '-b:a', '128k']));

function watching([key, sel]) {
  const v = sel ? document.querySelector(sel) : window.__v, out = window[key] = { frames: [], flashes: [], beeps: [], waits: [], clock: [], stops: [] };
  for (const e of ['pause', 'seeking']) v.addEventListener(e, () => out.stops.push(performance.now()));
  const c = Object.assign(document.createElement('canvas'), { width: 8, height: 8 }), cx = c.getContext('2d', { willReadFrequently: true });
  let lit = false;
  const frame = (now, md) => {
    if (out.done) return;
    out.frames.push([md.expectedDisplayTime || now, md.mediaTime]);
    cx.drawImage(v, 0, 0, 8, 8);
    const d = cx.getImageData(0, 0, 8, 8).data;
    let sum = 0;
    for (let i = 0; i < d.length; i += 4) sum += d[i];
    const on = sum / 64 > 128;
    if (on && !lit) out.flashes.push(md.mediaTime);
    lit = on;
    v.requestVideoFrameCallback(frame);
  };
  v.requestVideoFrameCallback(frame);
  v.addEventListener('waiting', () => out.waits.push(+v.currentTime.toFixed(2)));
  const ac = window.__ac ||= new AudioContext(), an = Object.assign(ac.createAnalyser(), { fftSize: 8192, smoothingTimeConstant: 0 });
  (v.__src ||= ac.createMediaElementSource(v)).connect(an);
  an.connect(ac.destination);
  const buf = new Float32Array(an.fftSize), rate = ac.sampleRate;
  const tick = () => {
    if (out.done) return;
    an.getFloatTimeDomainData(buf);
    if (!v.paused) out.clock.push([performance.now(), v.currentTime]);
    // When the newest sample is heard, on the page's clock.
    const ts = ac.getOutputTimestamp(), newest = ts.performanceTime + (ac.currentTime - ts.contextTime) * 1000;
    for (let i = 480; i < buf.length; i++) {
      if (Math.abs(buf[i]) < 0.15) continue;
      let quiet = true;
      for (let j = i - 480; j < i - 24 && quiet; j++) quiet = Math.abs(buf[j]) < 0.05;
      if (!quiet) continue;
      const at = newest - ((buf.length - i) / rate) * 1000;
      if (!out.beeps.some((b) => Math.abs(b - at) < 500)) out.beeps.push(at);
      break;
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

// Samples either side of a stop don't line up, and the clock isn't steady just after one.
function stretch(samples, b, stops) {
  const from = Math.max(-Infinity, ...stops.filter((x) => x <= b)), to = Math.min(Infinity, ...stops.filter((x) => x > b));
  if (from > b - 700) return [];
  return samples.filter(([at]) => Math.abs(at - b) < 1000 && at > from && at < to);
}

// -> [second, ms after it], or null. The soonest samples give the clock: the others only came late.
function onClock(w, samples, b) {
  const near = stretch(samples, b, w.stops);
  if (near.length < 20 || near.some(([, t], i) => i && t < near[i - 1][1])) return null;
  const zero = Math.min(...near.map(([at, t]) => at - t * 1000)), t = (b - zero) / 1000, k = Math.round(t);
  return [k, Math.round((t - k) * 1000)];
}
// On the video's own clock: where the sound was put.
const byClock = (w) => w.beeps.map((b) => onClock(w, w.clock, b)).filter(Boolean);
// On the frames shown, which the browser lines up a fraction of a frame differently each time.
const pairs = (w) => w.beeps.map((b) => onClock(w, w.frames, b)).filter((x) => x && w.flashes.some((f) => Math.abs(f - x[0]) < 0.05));

run(async () => {
  await api('POST', '/api/create', { name: 'sync' });
  const [beeps, hum] = await uploadAll([['beeps.mp4', made(SECS)], ['hum.mp4', made(SECS, true)]]);
  // Each clip starts on a whole second of the video, so that its flashes stay on whole seconds.
  const clip = (start, from) => ({ op: 'add_clip', item: beeps.id, track: 'V1', start, from, duration: CLIP });
  const tl = await api('POST', '/api/timelines', { name: 'Sync', size: '320x180', fps: 25, x: 0, y: 0, ops: [
    clip(0, 0), clip(CLIP, 30), clip(2 * CLIP, 5), clip(3 * CLIP, 40),
    { op: 'add_clip', item: hum.id, track: 'A1', start: 0, duration: 4 * CLIP }] });
  const hummed = tl.timeline.tracks.find((t) => t.clips.some((c) => c.item === hum.id));
  const p = await open();
  await p.waitForSelector(`.item[data-id="${tl.id}"] .tl-clip`);

  await p.evaluate((src) => {
    const v = window.__ref = Object.assign(document.createElement('video'), { src: src, muted: false, playsInline: true });
    v.id = 'ref';
    v.style.cssText = 'position:fixed;left:0;top:0;width:160px';
    document.body.append(v);
  }, beeps.url);
  await p.evaluate(watching, ['ref', '#ref']);
  await p.evaluate(async () => { await window.__ac.resume(); await window.__ref.play(); });
  await wait(12500);
  const refW = await p.evaluate(() => { window.ref.done = true; window.__ref.pause(); window.__ref.remove(); return window.ref; });
  const ref = pairs(refW).filter(([t]) => t >= 1);
  ok('the video as it is: its beeps found with its flashes',
    ref.length >= 9 && byClock(refW).length >= 9,
    { n: ref.length, apart: median(ref.map(([, d]) => d)) });

  await focus(p, tl.id);
  const H = timeline(p, tl.id);
  await p.evaluate((id) => { window.__v = moodboard.timeline(id).video; }, tl.id);
  await p.evaluate(watching, ['seen', null]);
  await p.click(H.sel + '.tl-play');
  await H.until((s, t) => s.t > t, { arg: MUTE, timeout: 30000 });
  let asked = 0;
  p.on('request', (r) => { if (/\/live\?.*part=audio/.test(r.url())) asked++; });
  const mutedAt = await p.evaluate((id) => moodboard.timeline(id).video.currentTime, tl.id);
  await p.click(`${H.sel}.tl-head[data-track="${hummed.id}"] .tl-muted`);
  await H.until((s, t) => s.t > t, { arg: JUMP[0], timeout: 30000 });
  const remade = asked;   // the jump may ask again too
  await H.seek(JUMP[1]);
  await H.until((s, end) => s.t > end - 1 || !s.playing, { arg: 4 * CLIP, timeout: 30000, polling: 200 });
  const seen = await p.evaluate(() => { window.seen.done = true; return window.seen; });
  // The beeps next to the jump are cut short.
  const edge = (k) => k === JUMP[0] - 1 || k === JUMP[0];
  const heard = byClock(seen).filter(([k]) => k >= 1 && !edge(k)), sure = median(byClock(refW).filter(([k]) => k >= 1).map(([, d]) => d));
  const off = heard.map(([k, d]) => [k, d - sure]), most = Math.max(...off.map(([, d]) => Math.abs(d)));
  // Sound out of place stays so until the next stream starts: a beep off alone is the measuring.
  const bad = (i) => Math.abs(off[i][1]) > 2, stray = off.map((_, i) => i).filter(bad);
  const placed = most <= 6 && stray.length <= 3 && stray.every((i) => i > 0 && i < off.length - 1 && !bad(i - 1) && !bad(i + 1));
  ok('its beeps heard all the way (half a minute: at least 24)', heard.length >= 24, { n: heard.length, beeps: seen.beeps.length });
  ok(
  'the sound is where the video itself has it, on its clock, all the way: through cuts, a track muted, a jump (within 2 ms, each; a few beeps, alone, to 6 ms)',
    placed, { most, stray: stray.map((i) => off[i]), off });
  const shown = pairs(seen).filter(([k]) => k >= 1 && !edge(k)), base = median(pairs(refW).filter(([k]) => k >= 1).map(([, d]) => d));
  const apart = shown.map(([k, d]) => [k, d - base]), far = Math.max(...apart.map(([, d]) => Math.abs(d)));
  ok('as seen: each beep with its flash as in the video itself (within 45 ms)', shown.length >= 24 && far <= 45, { far, apart });
  const steady = apart.filter(([k]) => k < MUTE).map(([, d]) => d);
  ok('as seen: no drift while a stream plays (its first 7 s within 3 ms)', steady.length >= 5 && Math.max(...steady) - Math.min(...steady) <= 3, steady);
  ok('the sound was made again for the track muted (once)', remade === 1, remade);
  // The start waits too, before the first frame.
  const waits = seen.waits.filter((t) => t > 0.5);
  ok('never waited but where the track was muted (awaited there) and for the jump',
    waits.length <= 2 && waits.every((t) => Math.abs(t - JUMP[1]) < 0.5 || Math.abs(t - mutedAt) < 0.1), { waits: seen.waits, mutedAt });
  ok('no errors', !errors.length, errors);
});

// Changes made to a timeline while it plays, and what playing costs the page.
const { api, errors, ok, run, wait } = require('./browser'), { video } = require('../lib/media');
const { uploadAll, open, focus, timeline, watchFrames, played, streamsAsked } = require('./timeline-kit');

const SECS = 20, LOW = 440, HIGH = 1000;

const made = (src, hz) => video(
  `${src}${src.includes('=') ? ':' : '='}size=640x360:rate=25:duration=${SECS}`,
  `sine=f=${hz}:duration=${SECS}:sample_rate=48000`
);

function listening(id) {
  const h = moodboard.timeline(id), v = h.video, W = window.W;
  W.tones = [];
  const c = Object.assign(document.createElement('canvas'), { width: 32, height: 18 }), cx = c.getContext('2d', { willReadFrequently: true });
  // Reading pixels back waits for the GPU, emulated and slow here: W.light leaves it out.
  W.look = (video) => {
    cx.drawImage(video, 0, 0, 32, 18);
    const d = cx.getImageData(0, 0, 32, 18).data;
    let red = 0;
    for (let i = 0; i < d.length; i += 4) red += d[i] - d[i + 1];
    return { red: red / (d.length / 4) };
  };
  h.stage.closest('.tl').querySelector('.tl-play').addEventListener('click', () => {
    const ac = new AudioContext(), an = Object.assign(ac.createAnalyser(), { fftSize: 8192, smoothingTimeConstant: 0 });
    ac.createMediaElementSource(v).connect(an);
    an.connect(ac.destination);
    const bins = new Float32Array(an.frequencyBinCount);
    const at = (hz) => { const k = Math.round(hz / (ac.sampleRate / an.fftSize)); return Math.max(bins[k - 1], bins[k], bins[k + 1]); };
    const ear = () => {
      requestAnimationFrame(ear);
      if (W.off) return;
      an.getFloatFrequencyData(bins);
      W.tones.push({ at: performance.now(), low: at(440), high: at(1000) });
    };
    requestAnimationFrame(ear);
  }, { once: true, capture: true });
}

// `stopped` and `on`: ms after the click. `ranOn`: s shown past `t`, as the browser may be a frame or so
// ahead of its clock.
function awaited(W, from, t) {
  const stop = W.pauses.find((x) => x[0] > from), play = stop && W.plays.find((x) => x > stop[0]);
  const first = play && W.frames.find((f) => f.at > play);
  const shown = W.frames.filter((f) => f.at > from && (!play || f.at < play)), after = W.frames.filter((f) => f.at > from);
  return {
    stopped: stop ? Math.round(stop[0] - from) : null, ranOn: +Math.max(stop ? stop[1] - t : 0, ...shown.map((f) => f.t - t)).toFixed(3),
    on: play ? Math.round(play - from) : null, first, back: after.slice(1).some((f, i) => f.t < after[i].t - 1e-3),
  };
}

run(async () => {
  await api('POST', '/api/create', { name: 'live' });
  const [pattern, red] = await uploadAll([['pattern.mp4', made('testsrc', LOW)], ['red.mp4', made('color=c=0xd02020', HIGH)]]);
  const tl = await api('POST', '/api/timelines', { name: 'Two', size: '640x360', fps: 25, x: 0, y: 0, ops: [
    { op: 'add_clip', item: pattern.id, track: 'V1', start: 0, duration: SECS },
    { op: 'add_clip', item: red.id, track: 'new', start: 0, duration: SECS }] });
  const top = tl.timeline.tracks[0];
  const p = await open();
  const asked = streamsAsked(p);
  const askedSince = (at) => ({
    video: asked.filter((a) => a.at >= at && a.part === 'video').length,
    audio: asked.filter((a) => a.at >= at && a.part === 'audio').length
  });
  await focus(p, tl.id);
  const H = timeline(p, tl.id), T = H.sel;
  await p.evaluate(watchFrames, tl.id);
  await p.evaluate(listening, tl.id);
  const now = () => p.evaluate(() => performance.now());

  await p.click(T + '.tl-play');
  await H.until((s) => s.t > 2.5, { timeout: 15000 });

  const toggle = async (which) => {
    await p.evaluate((id) => document.addEventListener('click', () => {
      window.W.clicked = performance.now();
      window.W.clickedT = moodboard.timeline(id).video.currentTime;
    }, { capture: true, once: true }), tl.id);
    const from = await now(), sent = Date.now();
    await p.click(`${T}.tl-head[data-track="${top.id}"] .tl-${which}`);
    await p.waitForTimeout(3000);
    const W = await p.evaluate(() => window.W), clicked = W.clicked || from, h = awaited(W, clicked, W.clickedT);
    return { W, from: clicked, h, how: played(W, h.first ? h.first.at : clicked, clicked + 3000), asked: askedSince(sent) };
  };

  await p.evaluate(() => { window.W.light = true; });
  let { W, from, h, how, asked: remade } = await toggle('muted');
  const before = W.tones.filter((x) => x.at < from && x.at > from - 1000), loud = Math.min(...before.map((x) => x.high));
  // The analyser hears the last 0.17 s at once, so what played before the click lingers that long.
  const after = W.tones.filter((x) => x.at > from + (h.on || 0) + 200), heard = Math.max(...after.map((x) => x.high));
  const kept = after.every((x) => x.low > Math.min(...before.map((y) => y.low)) - 12);
  ok('muted while playing: it stops where it was at once (within 0.1 s of the click, two frames at most), never going back, and goes on soon (within 0.8 s)',
    h.stopped !== null && h.stopped < 100 && h.ranOn < 0.09 && h.on !== null && h.on < 800 && !h.back,
    { stopped: h.stopped, ranOn: h.ranOn, on: h.on, back: h.back });
  ok('muted while playing: then its tone\'s never heard again; the other\'s goes on', after.length > 30 && heard < loud - 30 && kept,
    { loud: Math.round(loud), heard: Math.round(heard), kept });
  ok('muted while playing: then it plays on, never waiting or held (no 250 ms without a frame) or veiled',
    how.waits === 0 && how.gap < 250 && how.veiled === 0 && !how.back && how.went > 1.8, how);
  ok('muted while playing: only its sound is made again', JSON.stringify(remade) === '{"video":0,"audio":1}', remade);

  await p.evaluate(() => { window.W.light = false; });
  ({ W, from, h, how, asked: remade } = await toggle('hidden'));
  const reds = W.frames.filter((f) => h.first && f.at >= h.first.at).map((f) => Math.round(f.red));
  ok('hidden while playing: it stops where it was at once (within 0.1 s of the click, two frames at most), never going back, and goes on soon (within 1.5 s)',
    h.stopped !== null && h.stopped < 100 && h.ranOn < 0.09 && h.on !== null && h.on < 1500 && !h.back,
    { stopped: h.stopped, ranOn: h.ranOn, on: h.on, back: h.back });
  ok('hidden while playing: from its first frame on, what\'s under it shows (never the red again)', reds.length > 20 && reds.every((r) => r < 60),
    { first: reds.slice(0, 5), most: Math.max(...reds), before: Math.round(W.frames.filter((f) => f.at < from).at(-1)?.red) });
  ok('hidden while playing: then it plays on, never waiting or held or veiled',
    how.waits === 0 && how.gap < 250 && how.veiled === 0 && !how.back && how.went > 1.4, how);
  ok('hidden while playing: only its picture is made again', JSON.stringify(remade) === '{"video":1,"audio":0}', remade);

  const cdp = await p.context().newCDPSession(p);
  await cdp.send('Performance.enable');
  const metric = async () => Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics.map((m) => [m.name, m.value]));
  await p.evaluate(() => { window.W.off = true; });
  const m0 = await metric();
  await p.waitForTimeout(3000);
  const m1 = await metric();
  await p.evaluate(() => { window.W.off = false; });
  const layouts = m1.LayoutCount - m0.LayoutCount, styles = m1.RecalcStyleCount - m0.RecalcStyleCount;
  // The clock's text changes with each of the timeline's 25 frames a second.
  ok('playing: laid out again only as its clock changes, not each frame the screen shows (3 s)', layouts <= 3 * 25 + 10 && styles <= 3 * 25 + 30,
    {
      layouts, styles, script: Math.round((m1.ScriptDuration - m0.ScriptDuration) * 1000) + ' ms',
      task: Math.round((m1.TaskDuration - m0.TaskDuration) * 1000) + ' ms'
    });

  const ruler = await p.locator(T + '.tl-ruler').boundingBox(), y = ruler.y + ruler.height / 2;
  const left = await p.evaluate((sel) => document.querySelector(sel + '.tl-inner').getBoundingClientRect().left, T);
  const k = (await H.view()).onScreen, at = (s) => left + s * k;
  const sent = Date.now();
  await p.mouse.move(at(14), y);
  await p.mouse.down();
  for (let i = 1; i <= 30; i++) { await p.mouse.move(at(14 - i * 0.3), y); await wait(15); }
  await p.mouse.up();
  const rest = (await H.status()).t;
  await p.waitForTimeout(1500);
  const drag = askedSince(sent), on = (await H.status()).t;
  ok('dragged while playing: a stream once it rests, not one each move (30 moves)', drag.video <= 2 && drag.audio <= 2, drag);
  ok('dragged while playing: then on from where it was left', Math.abs(rest - 5) < 0.6 && on > rest + 0.5, { rest, on });

  await p.evaluate(() => { window.W.light = true; });
  const began = await now(), changes = 8;
  for (let i = 0; i < changes; i++) {
    await p.click(`${T}.tl-head[data-track="${top.id}"] .tl-muted`);
    await p.waitForTimeout(700);
  }
  const { frames, pauses } = await p.evaluate(() => window.W);
  const since = frames.filter((f) => f.at > began), backs = since.slice(1).filter((f, i) => f.t < since[i].t - 1e-3).map((f) => f.t);
  const stops = pauses.filter(([at]) => at > began).length;
  ok('changed 8 times in a row while playing: it stops each time, and never goes back a frame', stops === changes && !backs.length,
    { stops, backs });

  await H.pause();
  ok('no errors', !errors.length, errors);
});

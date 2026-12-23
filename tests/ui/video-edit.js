// A timeline edited by hand and by an assistant: the picture at the playhead, dropping, moving and
// trimming clips, splitting, muting, and the wheel over its tracks.
const { api, errors, ok, readFile, run, shot, wait } = require('./browser'), { wav } = require('../lib/media');
const { uploadAll, open, focus, timeline } = require('./timeline-kit');

const CLIP = 3;   // s: how long clip.mp4 is
const SAVED = 700, SETTLED = 400;   // ms: for an edit to be there; for a gesture to be over

// Runs in the page. How alike the server's frames at `t` and 0.1 s either side are to a screenshot of
// the preview: PSNR in dB, after the linear colour map that fits best, as a browser may decode an
// untagged video with another colour matrix.
async function likeness([shot, id, t]) {
  const screenshot = await createImageBitmap(await (await fetch('data:image/png;base64,' + shot)).blob());
  const { width: w, height: h } = screenshot;
  const pixels = (img) => {
    const g = new OffscreenCanvas(w, h).getContext('2d');
    g.drawImage(img, 0, 0, w, h);
    return g.getImageData(0, 0, w, h).data;
  };
  const frame = async (at) => {
    const img = new Image();
    img.src = `/api/boards/${filmothy.board.id}/timelines/${id}/frame?t=${at}&width=${w}`;
    await img.decode();
    return pixels(img);
  };
  // Gauss-Jordan elimination, for 4 unknowns.
  const solve = (matrix, b) => {
    const m = matrix.map((row, r) => [...row, b[r]]);
    for (let c = 0; c < 4; c++) {
      let best = c;
      for (let r = c + 1; r < 4; r++) if (Math.abs(m[r][c]) > Math.abs(m[best][c])) best = r;
      [m[c], m[best]] = [m[best], m[c]];
      for (let r = 0; r < 4; r++) {
        if (r === c) continue;
        const f = m[r][c] / m[c][c];
        for (let k = c; k < 5; k++) m[r][k] -= f * m[c][k];
      }
    }
    return m.map((row, r) => row[4] / row[r]);
  };
  const seen = pixels(screenshot);
  const psnr = (made) => {
    const xx = Array.from({ length: 4 }, () => new Float64Array(4)), xy = Array.from({ length: 3 }, () => new Float64Array(4));
    for (let i = 0; i < seen.length; i += 4) {
      const x = [made[i], made[i + 1], made[i + 2], 1];
      for (let r = 0; r < 4; r++) {
        for (let c = 0; c < 4; c++) xx[r][c] += x[r] * x[c];
        for (let channel = 0; channel < 3; channel++) xy[channel][r] += x[r] * seen[i + channel];
      }
    }
    const maps = xy.map((b) => solve(xx, b));
    let error = 0;
    for (let i = 0; i < seen.length; i += 4) {
      maps.forEach(([r, g, b, one], channel) => {
        error += (seen[i + channel] - (r * made[i] + g * made[i + 1] + b * made[i + 2] + one)) ** 2;
      });
    }
    return Math.round(10 * Math.log10(255 * 255 / (error / (seen.length * 0.75))) * 10) / 10;
  };
  return { at: psnr(await frame(t)), before: psnr(await frame(Math.max(0, t - 0.1))), after: psnr(await frame(t + 0.1)) };
}

async function picture({ p, T, H, tl, at, rulerY }) {
  const found = [];
  for (const s of [0.5, 1.5, 2.5]) {
    await p.mouse.click(at(s), rulerY);
    await wait(900);
    const { t } = await H.status(), shot = (await p.locator(T + '.tl-view').screenshot()).toString('base64');
    found.push(await p.evaluate(likeness, [shot, tl.id, t]));
  }
  ok('the preview is the server\'s frame at the playhead (PSNR, dB: at least 25, and 6 better than 0.1 s either side)',
    found.every((f) => f.at >= 25 && f.at > Math.max(f.before, f.after) + 6), found);
  const clock = await p.locator(T + '.tl-clock').textContent();
  ok('the clock says where', /^0:02\.15 \//.test(clock), clock);
}

async function drop({ p, T, at, get }, words) {
  const from = await p.evaluate((id) => { const r = filmothy.nodes.get(id).getBoundingClientRect(); return [r.x + 15, r.y + 10]; }, words.id);
  const lane = await p.locator(T + '.tl-lane').first().boundingBox();
  await p.mouse.move(...from);
  await p.mouse.down();
  await p.mouse.move(at(3.2), lane.y + 12, { steps: 15 });
  ok('a track lights up under what\'s dragged', await p.locator(T + '.tl-lane.drop').count() === 1);
  await p.mouse.up();
  await wait(SAVED);
  const added = (await get()).clips.find((c) => c.item === words.id);
  ok('dropped onto the track: a clip', added && added.track_name === 'V1' && Math.abs(added.start - 3.2) < 0.15, added);
  const back = await p.evaluate((id) => { const it = filmothy.all.get(id); return [it.x, it.y]; }, words.id);
  ok('the text stays where it was', back[0] === words.x && back[1] === words.y, back);
  return added;
}

async function moveAndTrim({ p, T, k, get }, added) {
  // Drags a clip by `seconds`, held at `grip(box)` px from its left edge; -> the clip as it is then.
  const drag = async (grip, seconds) => {
    const b = await p.locator(`${T}.tl-clip[data-clip="${added.id}"]`).boundingBox(), x = b.x + grip(b), y = b.y + b.height / 2;
    await p.mouse.move(x, y);
    await p.mouse.down();
    await p.mouse.move(x + seconds * k, y, { steps: 6 });
    await p.mouse.up();
    await wait(SAVED);
    return (await get()).clips.find((c) => c.id === added.id);
  };
  const moved = await drag((b) => b.width / 2, 1);
  ok('moved a second later', Math.abs(moved.start - added.start - 1) < 0.1, [added.start, moved.start]);
  const shorter = await drag((b) => b.width - 2, -1);
  ok('trimmed a second off its end', Math.abs(shorter.end - shorter.start - 2) < 0.1, shorter);
  const longer = await drag(() => 2, -0.5);
  ok('and half a second added at its start',
    Math.abs(longer.start - (shorter.start - 0.5)) < 0.1 && Math.abs(longer.end - shorter.end) < 0.01, longer);
}

async function splitAndMute({ p, T, tl, at, rulerY, get }, clip) {
  const parts = async () => (await get()).clips.filter((c) => c.item === clip.id).map((c) => [c.start, c.end]);
  await p.mouse.click(at(1), rulerY);
  const b = await p.locator(T + '.tl-clip').first().boundingBox();
  await p.mouse.click(b.x + 5, b.y + b.height / 2);
  await p.keyboard.press('s');
  await wait(SAVED);
  const split = await parts();
  ok('split in two at the playhead', split.join() === '0,1,1,3', split);
  await p.keyboard.press('Delete');
  await wait(SAVED);
  ok('the selected part removed', (await parts()).length === 1);
  await p.keyboard.press('Control+z');
  await wait(SAVED);
  ok('and back again (undo)', (await parts()).length === 2);

  await p.locator(`${T}.tl-head:has-text("A1") .tl-muted`).click();
  await wait(SAVED);
  ok('muted', (await get()).timeline.tracks.find((t) => t.name === 'A1').muted === true);
  await api('POST', `/timelines/${tl.id}/edit`, { ops: [{ op: 'add_track', kind: 'video', name: 'Titles' }] });
  await wait(1500);
  ok('an edit from elsewhere shows', await p.locator(`${T}.tl-head:has-text("Titles")`).count() === 1);
}

async function plays({ p, T, tl, at, rulerY }) {
  await p.mouse.click(at(0), rulerY);
  await p.locator(T + '.tl-play').click();
  await wait(1000);
  const clock = await p.locator(T + '.tl-clock').textContent();
  ok('it plays', !/^0:00\.00/.test(clock), clock);
  const how = await p.evaluate((id) => {
    const h = filmothy.timeline(id), s = h.status();
    return { stream: !!s.stream, near: Math.abs(h.video.currentTime - s.t) < 0.1, sound: !h.video.muted, shown: s.screen.live };
  }, tl.id);
  ok('it plays the video the server makes as it plays, with its sound; the playhead goes by it',
    how.stream && how.near && how.sound && how.shown, how);
  await shot(p, 'edit');
}

async function wheel({ p, T }) {
  const look = () => p.evaluate((sel) => {
    const { x, y, s } = filmothy.view, n = document.querySelector(sel + '.tl-scroll');
    return { x, y, s, left: n.scrollLeft, right: n.scrollWidth - n.clientWidth - n.scrollLeft };
  }, T);
  // The first track where it's in view: zooming may have scrolled the tracks.
  const overTracks = async () => {
    const lane = await p.locator(T + '.tl-lane').first().boundingBox(), seen = await p.locator(T + '.tl-scroll').boundingBox();
    await p.mouse.move(Math.max(lane.x, seen.x) + 40, lane.y + 10);
  };
  const turn = async (x, y, times = 1) => {
    const before = await look();
    for (let i = 0; i < times; i++) { await p.mouse.wheel(x, y); if (times > 1) await wait(30); }
    await wait(SETTLED);
    const after = await look();
    const still = before.x === after.x && before.y === after.y;
    return { before, after, still, board: [before.x - after.x, before.y - after.y], tracks: after.left - before.left };
  };
  await p.evaluate(() => filmothy.select(null));
  const ruler = await p.locator(T + '.tl-ruler').boundingBox();
  await p.mouse.click(ruler.x + 20, ruler.y + 8);
  ok('a click on the tracks doesn\'t select the timeline', await p.evaluate(() => !filmothy.selectedId));

  await overTracks();
  let r = await turn(0, 120);
  ok('up and down over the tracks pans the board', Math.abs(r.board[1] - 120) < 2 && r.before.s === r.after.s, r);
  r = await turn(120, 0);
  ok('sideways, with all of them in view: the board\'s too', Math.abs(r.board[0] - 120) < 2, r);
  for (let i = 0; i < 2; i++) await p.locator(T + '.tl-zoom').nth(1).click();
  await overTracks();
  r = await turn(120, 0);
  ok('sideways scrolls the tracks, not the board', r.tracks > 0 && r.still, r);
  r = await turn(0, 150);
  ok('up and down still pans the board, the tracks stay', r.tracks === 0 && Math.abs(r.board[1] - 150) < 2, r);
  await overTracks();
  await p.keyboard.down('Shift');
  r = await turn(0, 150);
  await p.keyboard.up('Shift');
  ok('Shift and a mouse wheel scroll them', r.tracks > 0, r);
  r = await turn(300, 0, 30);
  ok('to their end and on, one gesture: the board stays put', r.after.right < 2 && r.still, r);
}

run(async () => {
  await api('POST', '/api/boards', { name: 'edit' });
  const [clip, tone] = await uploadAll(
    [['clip.mp4', readFile('clip.mp4')], ['tone.wav', wav(2, (s) => 0.27 * Math.sin(2600 * s) * (1 + Math.sin(2 * s)))]],
    (it) => (it.kind === 'audio' ? it.wave : it.seconds)
  );
  const words = await api('POST', '/texts', { text: 'Hello', x: 500, y: 700 });
  const tl = await api('POST', '/timelines', {
    name: 'Cut', aspect: '16:9', x: 500, y: 0, ops: [{ op: 'add_clip', item: clip.id }, { op: 'add_clip', item: tone.id }],
  });
  const p = await open(), H = timeline(p, tl.id), T = H.sel;
  // Where things are on screen, at the board's zoom now.
  const layout = async () => {
    const ruler = await p.locator(T + '.tl-ruler').boundingBox(), k = (await p.locator(T + '.tl-clip').first().boundingBox()).width / CLIP;
    return { p, T, H, tl, k, at: (s) => ruler.x + s * k, rulerY: ruler.y + 8, get: () => api('GET', '/timelines/' + tl.id) };
  };
  await focus(p, tl.id);
  ok('tracks drawn', (await p.locator(T + '.tl-head').count()) === 2 && (await p.locator(T + '.tl-clip').count()) === 2);
  await picture(await layout());

  await p.evaluate(() => filmothy.fit());
  await wait(1200);
  const bars = await p.locator(`.item[data-id="${tone.id}"] .aud-wave i`).count();
  ok('a sound shows its shape', bars === 96, bars);
  const here = await layout();
  await moveAndTrim(here, await drop(here, words));
  await splitAndMute(here, clip);
  await plays(here);
  await wheel(here);
  ok('no errors', !errors.length, errors);
});

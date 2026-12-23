// A large board on a phone: panning, pinching, tapping, editing.
const {
  PHONE, centerOf, countMissing, errors, itemSelector, newPage, ok, openBoard, run, setView, shot, touchWith,
} = require('./browser');

async function measureFrames(page, act) {
  await page.evaluate(() => {
    window.frameTimes = [];
    window.measuring = true;
    let last = performance.now();
    const note = (now) => {
      frameTimes.push(now - last);
      last = now;
      if (measuring) requestAnimationFrame(note);
    };
    requestAnimationFrame(note);
  });
  await act();
  return page.evaluate(() => {
    measuring = false;
    const times = frameTimes.slice(2).sort((a, b) => a - b);
    return {
      median: Math.round(times[times.length >> 1]), p95: Math.round(times[Math.floor(times.length * .95)]), worst: Math.round(times.at(-1)),
    };
  });
}

// Puts a place on the board that's 150 px from any item at (200, 450) on the screen.
function goToEmptyPlace() {
  const boxes = [...moodboard.boxes.values()];
  const isEmpty = (x, y) => !boxes.some((b) => x > b.x0 - 150 && x < b.x1 + 150 && y > b.y0 - 150 && y < b.y1 + 150);
  let place;
  for (let y = 500; y < 25000 && !place; y += 100) {
    for (let x = 0; x < 6000 && !place; x += 100) if (isEmpty(x, y)) place = { x, y };
  }
  Object.assign(moodboard.view, { s: 1, x: 200 - place.x, y: 450 - place.y });
  moodboard.applyView();
}

const viewOf = (page) => page.evaluate(() => ({ ...moodboard.view }));
const deselect = (page) => page.evaluate(() => moodboard.select(null));
const unlock = (page) => page.evaluate(() => moodboard.setLocked(false));

async function showAt(page, id, left) {
  await page.evaluate(([id, left]) => {
    const item = moodboard.items.get(id);
    Object.assign(moodboard.view, { s: .5, x: left - item.x * .5, y: 250 - item.y * .5 });
    moodboard.applyView();
  }, [id, left]);
  await page.waitForTimeout(900);
}

async function doubleTap(page, x, y) {
  for (let i = 0; i < 2; i++) {
    await page.touchscreen.tap(x, y);
    await page.waitForTimeout(90);
  }
}

async function checkMoving(page) {
  const session = await page.context().newCDPSession(page), touch = touchWith(session);
  const slowDown = (rate) => session.send('Emulation.setCPUThrottlingRate', { rate });
  await slowDown(4);
  let missing = 0;
  const start = await viewOf(page);
  const panning = await measureFrames(page, async () => {
    for (let k = 0; k < 4; k++) {
      await touch('touchStart', [[200, 650]]);
      for (let i = 1; i <= 20; i++) {
        await touch('touchMove', [[200, 650 - i * 25]]);
        if (i % 5 === 0) missing += await countMissing(page);
      }
      await touch('touchEnd', []);
    }
  });
  const panned = await viewOf(page);
  ok('one finger pans', panned.y < start.y - 1500 && panned.s === start.s && !missing,
    { ...panning, moved: Math.round(start.y - panned.y), missing });
  ok('panning selects nothing', await page.evaluate(() => !moodboard.selectedId));

  const pinching = await measureFrames(page, async () => {
    for (const [from, step] of [[120, -3.2], [40, 3.2]]) {
      const fingers = (i) => [[195 - from - i * step, 400], [195 + from + i * step, 400]];
      await touch('touchStart', fingers(0));
      for (let i = 1; i <= 25; i++) {
        await touch('touchMove', fingers(i));
        if (i % 5 === 0) missing += await countMissing(page);
      }
      await touch('touchEnd', []);
    }
  });
  const before = panned.s, after = (await viewOf(page)).s;
  ok('two fingers zoom, no gaps, and back to where it was', !missing && Math.abs(after / before - 1) < .07,
    { ...pinching, before, after, missing });
  await slowDown(1);
}

async function checkVideo(page) {
  const videoId = await page.evaluate(() =>
    [...moodboard.items.values()].find((item) => item.kind === 'video' && item.w <= 600 && item.w > 200).id);
  await showAt(page, videoId, 40);
  const video = itemSelector(videoId) + ' ';
  await page.touchscreen.tap(...await centerOf(page, video + '.vid-play'));
  await page.waitForTimeout(1200);
  const player = await page.evaluate((video) => {
    const player = document.querySelector(video + 'video');
    return { has: !!player, error: player?.error?.code, paused: player?.paused };
  }, video);
  ok('tap on play gives it a player', player.has, player);
  await shot(page, 'video');
}

async function checkImage(page) {
  await deselect(page);
  await showAt(page, await page.evaluate(() => [...moodboard.items.values()].find((item) => item.kind === 'image' && item.w < 600).id), 60);
  const image = await page.evaluate(() => [...moodboard.nodes].find(([id, node]) => {
    const box = node.getBoundingClientRect();
    return moodboard.items.get(id).kind === 'image' && box.x > 5 && box.right < 385 && box.y > 90 && box.bottom < 650;
  })?.[0]);
  if (image) {
    const box = await (await page.$(itemSelector(image))).boundingBox(), tap = () => page.touchscreen.tap(box.x + box.width / 2, box.y + 30);
    await tap();
    await page.waitForTimeout(300);
    ok('locked: tap selects, no toolbar', await page.evaluate((id) =>
      moodboard.selectedId === id && getComputedStyle(moodboard.nodes.get(id).querySelector('.tools')).display === 'none', image));
    await unlock(page);
    await page.waitForTimeout(500);
    await tap();
    await page.waitForTimeout(400);
    const tools = await page.evaluate((id) => {
      const box = moodboard.nodes.get(id).querySelector('.tools-inner').getBoundingClientRect();
      return { left: Math.round(box.x), right: Math.round(box.right), top: Math.round(box.y), height: Math.round(box.height) };
    }, image);
    ok('unlocked: toolbar on screen', tools.left >= 0 && tools.right <= 390 && tools.top > 0, tools);
  } else ok('an image on screen to tap', false);
  await shot(page, 'tools');
}

async function checkTexts(page) {
  await unlock(page);
  await deselect(page);
  const text = await page.evaluate(() => [...moodboard.items.values()].find((item) => item.kind === 'text' && item.y > 0).id);
  await page.evaluate((id) => moodboard.focusItem(id), text);
  await page.waitForTimeout(700);
  const words = await (await page.$(itemSelector(text) + ' .text')).boundingBox();
  await deselect(page);
  await doubleTap(page, words.x + 10, words.y + words.height / 2);
  await page.waitForTimeout(250);
  ok('double tap edits that text', await page.evaluate((id) => moodboard.editing?.closest('.item')?.dataset.id === id, text));
  await page.keyboard.press('Escape');
  await deselect(page);
  await page.evaluate(goToEmptyPlace);
  await page.waitForTimeout(500);
  await doubleTap(page, 200, 450);
  await page.waitForTimeout(200);
  ok('double tap on empty board adds a text',
    await page.evaluate(() => moodboard.editing?.textContent === '' && !moodboard.editing.closest('.item').dataset.id));
  await page.keyboard.press('Escape');
}

run(async () => {
  const page = await newPage({ ...PHONE, deviceScaleFactor: 3 });
  await openBoard(page);
  await page.waitForTimeout(1900);
  ok('locked by default, page does not overflow',
    await page.evaluate(() => moodboard.locked && document.documentElement.scrollWidth <= innerWidth));
  await setView(page, { s: .5, x: 20, y: 90 });
  await page.waitForTimeout(900);
  await shot(page, 'view');

  await checkMoving(page);
  await checkVideo(page);
  await checkImage(page);
  await checkTexts(page);

  await deselect(page);
  await page.evaluate(() => moodboard.openGen({ mode: 'video' }));
  await page.waitForTimeout(700);
  await shot(page, 'gen');
  ok('nothing sticks out', await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  ok('no errors', !errors.length, errors);
});

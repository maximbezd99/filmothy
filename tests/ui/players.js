// At most 3 players, which move from video to video.
const { api, errors, itemSelector, newPage, ok, openBoard, readFile, run, setView, shot, upload } = require('./browser');

run(async () => {
  await api('POST', '/api/create', { name: 'p' });
  const ids = [];
  for (let i = 0; i < 12; i++) {
    const different = Buffer.concat([readFile('clip.mp4'), Buffer.from([0xec, 0x81, i])]);
    const { id } = await upload(`c${i}.mp4`, { x: (i % 4) * 440, y: Math.floor(i / 4) * 300 }, different);
    ids.push(id);
  }
  const videos = ids.map((id) => itemSelector(id) + ' ');
  const page = await newPage({ viewport: { width: 1800, height: 1000 } });
  page.on('console', (message) => { if (message.type() === 'error') errors.push(message.text()); });
  await page.addInitScript(() => {
    const createElement = document.createElement.bind(document);
    window.playersMade = 0;
    document.createElement = (tag, options) => {
      if (tag === 'video') window.playersMade++;
      return createElement(tag, options);
    };
  });
  await openBoard(page);
  await page.waitForTimeout(300);
  await setView(page, { x: 30, y: 30, s: 1 });
  await page.waitForFunction(() => moodboard.items.size === 12 && [...moodboard.items.values()].every((item) => item.poster),
    null, { timeout: 25000 });
  const onlyStills = () => !document.querySelector('#world video')
    && [...document.querySelectorAll('.vid-still')].every((still) => still.naturalWidth > 0);
  await page.waitForFunction(onlyStills, null, { timeout: 5000 }).catch(() => {});

  const countPlayers = () => page.evaluate(() => document.querySelectorAll('#world video').length);
  const countMade = () => page.evaluate(() => playersMade);
  ok('stills made for all, no player', await page.evaluate(onlyStills), await countMade());

  const stateOf = (i) => page.evaluate(([id, video]) => {
    const player = document.querySelector(video + 'video'), box = document.querySelector(video + '.vid');
    return {
      has: !!player, paused: player?.paused, time: player?.currentTime, frame: !!box.querySelector('canvas.vid-still'), at: moodboard.videoAt(id),
      line: parseFloat(document.querySelector(video + '.vid-bar i').style.width || 0), started: box.classList.contains('started'),
    };
  }, [ids[i], videos[i]]);
  const statesOf = (...which) => Promise.all(which.map(stateOf));
  const pointAt = (i) => page.hover(videos[i] + '.vid');
  const toggle = (i) => page.click(videos[i] + '.vid-toggle');

  let most = 0;
  const stoppedAt = [];
  for (let i = 0; i < 12; i++) {
    await page.click(videos[i] + '.vid-play');
    await page.waitForTimeout(350);
    await pointAt(i);
    await toggle(i);
    stoppedAt.push((await stateOf(i)).time);
    most = Math.max(most, await countPlayers());
  }
  ok('12 played one after another: never over 3', most === 3 && stoppedAt.every((time) => time > 0.1), { most, made: await countMade() });
  ok('elements reused', await countMade() <= 4);

  await page.mouse.move(1790, 990);
  let first = await stateOf(0);
  ok('first one kept its frame, place and line',
    !first.has && first.frame && Math.abs(first.at - stoppedAt[0]) < 0.06 && first.line > 2 && first.started, first);
  await shot(page, 'p1');
  await pointAt(0);
  await page.waitForTimeout(150);
  ok('pointing at it gives it a player again', (await stateOf(0)).has && await countPlayers() === 3);
  await toggle(0);
  await page.waitForTimeout(250);
  first = await stateOf(0);
  ok('goes on where it was', !first.paused && first.time >= stoppedAt[0] - 0.05 && first.time < stoppedAt[0] + 0.6, [stoppedAt[0], first.time]);

  for (const i of [1, 2]) {
    await pointAt(i);
    await toggle(i);
  }
  await page.waitForTimeout(200);
  await pointAt(8);
  await page.waitForTimeout(200);
  ok('pointing takes nothing from playing ones',
    (await statesOf(0, 1, 2)).every((video) => video.has && !video.paused) && !(await stateOf(8)).has);
  // (8 was played before, so it has no big play button: its line starts it)
  await page.evaluate((video) => document.querySelector(video + '.vid-bar').focus(), videos[8]);
  await page.keyboard.press('Space');
  await page.waitForTimeout(350);
  const [oldest, second, third, fourth] = await statesOf(0, 1, 2, 8);
  ok('playing a fourth stops the first',
    !oldest.has && oldest.frame && second.has && third.has && fourth.has && !fourth.paused && await countPlayers() === 3,
    [oldest, second, third, fourth].map((video) => video.has));

  for (const i of [3, 4, 5, 6, 7]) {
    const line = await (await page.$(videos[i] + '.vid-bar')).boundingBox();
    await page.mouse.move(line.x + line.width * 0.5, line.y + line.height - 3);
    await page.mouse.down();
    await page.waitForTimeout(250);
    await page.mouse.up();
  }
  await page.waitForTimeout(200);
  const dragged = await stateOf(7);
  ok('dragging a line gets a player', dragged.has && Math.abs(dragged.time - 1.5) < 0.3 && await countPlayers() <= 3, dragged);
  await page.evaluate((id) => moodboard.focusItem(id), ids[11]);
  await page.waitForTimeout(500);
  ok('selecting', await countPlayers() <= 3);
  ok('no errors', !errors.length, errors);
});

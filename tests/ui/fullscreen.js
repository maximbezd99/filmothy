const { api, itemSelector, newPage, ok, openBoard, run, shot, upload } = require('./browser');

run(async () => {
  await api('POST', '/api/create', { name: 'fs' });
  const video = itemSelector((await upload('clip.mp4')).id) + ' ';
  const page = await newPage({ viewport: { width: 1000, height: 700 } }, 6000);
  page.on('pageerror', (e) => ok('no errors', false, e.message));
  await openBoard(page);
  await page.waitForSelector(video + '.vid');
  await page.waitForTimeout(700);

  const stateNow = () => page.evaluate((video) => {
    const player = document.querySelector(video + 'video'), { style } = document.querySelector(video);
    return {
      fullscreen: !!document.fullscreenElement, paused: player.paused, selected: !!document.querySelector('.item.selected'),
      focus: document.activeElement.className || document.activeElement.tagName, place: style.transform + style.left + style.top,
    };
  }, video);
  const togglesTwice = async (name, act) => {
    for (const n of [1, 2]) {
      const before = await stateNow();
      await act();
      await page.waitForTimeout(500);
      const after = await stateNow();
      const toggled = before.paused !== after.paused;
      ok(`${name} ${n}`, after.fullscreen && toggled && before.place === after.place && !after.selected, [before, after]);
    }
  };
  const pressSpace = () => page.keyboard.press('Space');

  await page.hover(video + '.vid');
  await page.click(video + '.vid-full');
  await page.waitForTimeout(900);
  const entered = await stateNow();
  ok('fullscreen, playing', entered.fullscreen && !entered.paused, entered);
  await page.mouse.move(500, 300);
  await page.waitForTimeout(200);
  await shot(page, 'fs1');
  await togglesTwice('space', pressSpace);
  await togglesTwice('picture click', () => page.mouse.click(500, 300));
  await togglesTwice('space after click', pressSpace);
  await togglesTwice('play button', () => page.mouse.click(32, 650));

  const viewNow = () => page.evaluate(() => JSON.stringify(moodboard.view));
  const view = await viewNow();
  await page.mouse.move(500, 300);
  await page.mouse.wheel(0, 200);
  await page.waitForTimeout(300);
  ok('wheel leaves the board alone', view === await viewNow());
  await page.evaluate(() => document.activeElement.blur());
  await togglesTwice('space, not focused', pressSpace);
  await shot(page, 'fs2');

  await page.evaluate(() => document.exitFullscreen());
  await page.waitForTimeout(500);
  const left = await stateNow();
  ok('left fullscreen', !left.fullscreen, left);
  ok('no browser controls on the board', !await page.$eval(video + 'video', (player) => player.controls));
});

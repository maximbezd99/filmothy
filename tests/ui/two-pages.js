// The same board open twice, on a desktop and a phone: playing, undo, retrying and dismissing.
const {
  BASE, PHONE, boardUrl, api, callTool, errors, itemSelector, itemWithStill, newPage, ok, run, setView, shot, upload,
} = require('./browser');

run(async () => {
  await api('POST', '/api/boards', { name: 'two' });
  const { id } = await upload('clip.mp4', { x: 0, y: 0 }), video = itemSelector(id);
  const open = async (options) => {
    const page = await newPage(options);
    await page.goto(boardUrl());
    await page.waitForSelector('.item.video');
    return page;
  };
  const desktop = await open({ viewport: { width: 1300, height: 850 } }), phone = await open(PHONE);
  await itemWithStill(id);
  const kinds = (await callTool('view_images')).result.content.map((part) => part.type);
  ok('MCP sees the still', kinds.includes('image'), kinds.join());

  await desktop.evaluate(() => filmothy.setLocked(true));
  await desktop.click(video + ' .vid-play');
  await desktop.waitForTimeout(500);
  ok('plays while locked', await desktop.$eval(video + ' video', (player) => !player.paused));
  const { x } = await desktop.evaluate(() => {
    filmothy.setLocked(false);
    return { ...filmothy.view };
  });
  await setView(desktop, { x: x - 5000 });
  await desktop.waitForTimeout(400);
  ok('stops when scrolled away', await desktop.evaluate((id) => {
    const players = [...document.querySelectorAll('video'), filmothy.spare.get(id)?.querySelector('video')];
    return players.every((player) => !player || player.paused);
  }, id));
  await setView(desktop, { x });

  await desktop.evaluate((id) => filmothy.deleteItem(id), id);
  await desktop.waitForFunction((video) => !document.querySelector(video), video);
  await desktop.evaluate(() => document.activeElement.blur());
  await desktop.keyboard.press('Control+z');
  await desktop.waitForSelector(video);
  const { poster } = await api('GET', '/items/' + id), { id: board } = await api('GET', '');
  ok('delete + undo keeps the still', poster && (await fetch(`${BASE}/files/${board}/${poster}`)).ok, poster);

  await api('POST', '/videos/generate', { prompt: 'FAIL one', x: 0, y: 260 });
  await Promise.all([desktop, phone].map((page) => page.waitForSelector('.generating.failed', { timeout: 15000 })));
  await desktop.click('.generating.failed button:has-text("Try again")');
  await phone.waitForFunction(() => document.querySelector('.generating') && !document.querySelector('.generating.failed'));
  ok('try again restarts it on both', true);
  await phone.waitForSelector('.generating.failed', { timeout: 15000 });
  await desktop.waitForSelector('.generating.failed');
  await desktop.click('.generating.failed button:has-text("Dismiss")');
  await phone.waitForFunction(() => !document.querySelector('.generating'));
  ok('dismissed on both', true);

  await phone.evaluate(() => filmothy.setLocked(false));
  await phone.click('#add-gen');
  await phone.click('#gen-mode-video');
  await phone.waitForSelector('#gen-opts select');
  await phone.waitForTimeout(400);
  await shot(phone, '12-phone');
  ok('no errors', !errors.length, errors);
});

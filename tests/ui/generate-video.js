// Videos on the board and generating them: the form, prices, progress, failures. Desktop and phone.
const fs = require('fs'), path = require('path');
const { BASE, FILES, PHONE, api, errors, itemSelector, itemWithStill, newPage, ok, run, shot, upload } = require('./browser');

const placeIn = (page, selector, down) => page.$eval(selector, (node, down) => {
  const box = node.getBoundingClientRect();
  return [box.x + 30, box.y + down];
}, down);

async function checkPlaying(desktop, clip) {
  const video = itemSelector(clip.id);
  await desktop.click(video + ' .vid-play');
  await desktop.waitForTimeout(700);
  ok('plays', await desktop.$eval(video + ' video', (player) => !player.paused && player.currentTime > 0.2));
  await desktop.hover(video + ' .vid');
  await desktop.click(video + ' .vid-toggle');
  ok('pauses', await desktop.$eval(video + ' video', (player) => player.paused));
  await desktop.mouse.click(...await placeIn(desktop, video, 40));
  await shot(desktop, '1-item');
}

async function checkForm(desktop, start, end) {
  const picture = itemSelector(start.id);
  await desktop.mouse.click(...await placeIn(desktop, picture, 140));
  await desktop.click(picture + ' [title="Use in a video…"]');
  const uses = await desktop.$$eval('.ref-menu .ref-opt', (options) => options.map((option) => option.firstChild.firstChild.textContent));
  ok('asks what it is for', uses.join() === 'Start frame,End frame,Reference');
  await shot(desktop, '1b-ask');
  await desktop.click('.ref-menu .ref-opt >> nth=0');
  await desktop.waitForSelector('#gen-opts select');
  await desktop.waitForTimeout(400);

  const price = () => desktop.textContent('#gen-model .chip-price');
  const warning = () => desktop.textContent('.ref-warn');
  const chooseModel = async (words) => {
    await desktop.fill('#gen-search', words);
    await desktop.keyboard.press('Enter');
  };
  ok('shape follows frame', await desktop.evaluate(() => moodboard.gen.aspect) === '9:16');
  ok('length fitted to veo', await desktop.evaluate(() => moodboard.gen.duration) === 4, await price());
  await shot(desktop, '2-panel');
  const priceWithSound = await price();
  await desktop.click('.gen-sound');
  ok('sound changes price', priceWithSound !== await price(), priceWithSound + ' -> ' + await price());
  await desktop.click('#gen-model');
  await desktop.waitForTimeout(200);
  await shot(desktop, '3-menu');
  await chooseModel('runway');
  const fitted = await desktop.evaluate(() =>
    [moodboard.gen.duration, moodboard.gen.resolution, document.querySelector('.gen-sound').disabled].join());
  ok('runway fitted', fitted === '4,720p,true', await price());
  await desktop.evaluate((id) => moodboard.addRefs([moodboard.refFromItem(moodboard.items.get(id))], 'end'), end.id);
  ok('warns on end frame', /can't end/.test(await warning()));
  await desktop.click('#gen-model');
  await chooseModel('wan');
  const roles = await desktop.$$eval('.ref-role', (found) => found.map((role) => role.textContent).join());
  ok('wan takes both', !(await warning()) && roles === 'Start,End');
}

async function checkGenerating(desktop, phone) {
  await desktop.fill('#gen-prompt', 'NEED8 petals falling');
  await desktop.keyboard.press('Enter');
  await phone.waitForSelector('.generating');
  ok('other page sees the placeholder', true);
  await desktop.waitForTimeout(2500);
  ok('one placeholder', (await desktop.$$('.generating')).length === 1, await desktop.textContent('.generating .g-meta'));
  await shot(desktop, '4-running');

  await api('POST', '/api/videos/generate', { prompt: 'FAIL scary thing', x: 700, y: 400 });
  await desktop.reload({ waitUntil: 'domcontentloaded', timeout: 30000 });   // (the videos needn't have loaded)
  await desktop.waitForSelector('.generating');
  ok('survives reload', true);
  await Promise.all([desktop, phone].map((page) => page.waitForFunction(() => {
    const count = (selector) => document.querySelectorAll(selector).length;
    return count('.item.video') === 2 && count('.generating') === 1 && count('.generating.failed') === 1;
  }, null, { timeout: 15000 })));
  ok('video arrived and failure shown, on both pages', true);
  await desktop.waitForTimeout(600);
  await Promise.all([shot(desktop, '5-done'), shot(phone, '6-phone')]);
}

async function checkHistory(desktop) {
  await desktop.click('#gens-btn');
  await desktop.waitForSelector('.gen-row-item');
  await desktop.waitForTimeout(400);
  await shot(desktop, '7-list');
  await desktop.click('.gen-row-item.live [title="Details"]');
  await desktop.waitForTimeout(600);
  await shot(desktop, '8-details');
  await desktop.click('.gd-modal .gd-regen');
  await desktop.waitForTimeout(500);
  const again = await desktop.evaluate(() => {
    const { mode, model, refs, aspect } = moodboard.gen;
    return [mode, model, refs.map((ref) => ref.role).join('+'), aspect].join();
  });
  ok('again keeps choices', again === 'video,alibaba/wan-3.0,start+end,9:16', again);
}

async function checkRefusal(desktop) {
  await desktop.fill('#gen-prompt', 'REFUSE this');
  await desktop.keyboard.press('Enter');
  await desktop.waitForFunction(() => document.querySelectorAll('.generating.failed').length === 2);
  ok('refusal shown', true);
  await desktop.click('#add-gen');
  await desktop.click('#gen-mode-image');
  await desktop.waitForTimeout(400);
  ok('image mode back', await desktop.evaluate(() => moodboard.gen.model === 'google/gemini-3.1-flash-image'
    && document.querySelector('#gen-opts').hidden && !!document.querySelector('.gen-row #gen-aspects')));
  await shot(desktop, '9-image');
  await desktop.click('#gen-close');
}

async function checkAddingFiles(desktop) {
  const waitForVideos = (count) =>
    desktop.waitForFunction((count) => document.querySelectorAll('.item.video').length === count, count);
  await desktop.setInputFiles('#file-input', path.join(FILES, 'clip.mp4'));
  await waitForVideos(3);
  ok('upload via picker', true);
  fs.copyFileSync(path.join(FILES, 'clip.mp4'), path.join((await api('GET', '/api/board')).path, 'dropped.mp4'));
  await waitForVideos(4);
  ok('file put in the folder', true);
}

async function showPanelOnPhone(phone) {
  await phone.evaluate(() => moodboard.setLocked(false));
  await phone.click('#add-gen');
  await phone.click('#gen-mode-video');
  await phone.waitForSelector('#gen-opts select');
  await phone.waitForTimeout(400);
  await shot(phone, '10-phone-panel');
}

async function checkGoingHome(desktop) {
  const asked = [];
  desktop.on('request', (request) => {
    if (/\/api\/(search|board|items)/.test(request.url())) asked.push({ at: Date.now(), url: request.url() });
  });
  await desktop.click('#back-btn');
  await desktop.waitForSelector('#home:not([hidden])');
  const home = Date.now();
  await desktop.waitForTimeout(2500);
  await shot(desktop, '11-home');
  // (what's on its way as the board closes may still ask)
  const late = asked.filter(({ at }) => at > home).map(({ url }) => url);
  ok('nothing asks about a closed board', !late.length, late);
}

run(async () => {
  await api('POST', '/api/create', { name: 'ui' });
  const start = await upload('tall.png', { x: 0, y: 0 }), end = await upload('tall2.png', { x: 340, y: 0 });
  const clip = await upload('clip.mp4', { x: 700, y: 0 });
  ok('mp4 probed', clip.kind === 'video' && clip.iw === 640 && clip.ih === 360 && Math.abs(clip.seconds - 3) < 0.1, clip.seconds);

  const postersSent = [];
  const open = async (options) => {
    const page = await newPage(options);
    page.on('request', (request) => { if (request.url().endsWith('/poster')) postersSent.push(request.url()); });
    page.on('console', (message) => { if (message.type() === 'error') errors.push(message.text()); });
    await page.goto(BASE);
    await page.waitForSelector('.item.video');
    return page;
  };
  const [desktop, phone] = await Promise.all([open({ viewport: { width: 1300, height: 850 } }), open(PHONE)]);
  const { poster } = await itemWithStill(clip.id);
  ok('the server’s poster, none from the page', poster?.startsWith('.frames/') && !postersSent.length, [poster, postersSent]);

  await checkPlaying(desktop, clip);
  await checkForm(desktop, start, end);
  await checkGenerating(desktop, phone);
  await checkHistory(desktop);
  await checkRefusal(desktop);
  await checkAddingFiles(desktop);
  await showPanelOnPhone(phone);
  const unexpected = errors.filter((message) => !/status of 502/.test(message));   // (checkRefusal's)
  ok('no errors', !unexpected.length, unexpected);
  await checkGoingHome(desktop);
});

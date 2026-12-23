// References and start/end frames for generation, @ in the description, reloading after an update.
const fs = require('fs');
const { api, boardUrl, errors, itemSelector, newPage, ok, request, run, shot, upload } = require('./browser');

// What was asked of the stand-in for OpenRouter, the last one that matches.
function lastAsked(prompt) {
  const log = fs.readFileSync(process.env.OUT + '/../mock.log', 'utf8').trim().split('\n');
  return log.map((line) => JSON.parse(line)).findLast((asked) => prompt.test(asked.prompt));
}

async function pastePicture() {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 40;
  const blob = await new Promise((resolve) => canvas.toBlob(resolve)), clipboardData = new DataTransfer();
  clipboardData.items.add(new File([blob], 'x.png', { type: 'image/png' }));
  document.querySelector('#gen-prompt').dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
}

const roles = (page) => page.$$eval('.ref-chip .ref-role', (found) => found.map((role) => role.textContent).join());
// The empty slots, those that take nothing now with a '-'.
const slots = (page) => page.$$eval('.ref-slot', (found) =>
  found.map((slot) => slot.textContent + (slot.classList.contains('blocked') ? '-' : '')).join());
const warning = (page) => page.textContent('.ref-warn');
const prompt = (page) => page.$eval('#gen-prompt', (field) => field.value);
const pickPicture = (page, n) => page.click(`.ref-pick-cell >> nth=${n}`);
const waitForModel = (page) => page.waitForFunction(() => filmothy.modelInfo(filmothy.gen.model));

async function chooseModel(page, words) {
  await page.click('#gen-model');
  await page.fill('#gen-search', words);
  await page.keyboard.press('Enter');
}

async function startPrompt(page, text) {
  await page.fill('#gen-prompt', '');
  await page.click('#gen-prompt');
  await page.keyboard.type(text);
}

async function checkFrames(page) {
  await page.click('#add-gen');
  await page.click('#gen-mode-video');
  await page.waitForSelector('.ref-slot');
  await waitForModel(page);
  ok('empty slots', await slots(page) === 'Start,End,Reference', await slots(page));
  await shot(page, '20-slots');

  await page.click('.ref-slot[data-role=end]');
  await page.waitForSelector('.ref-pick-cell');
  await shot(page, '21-pick-end');
  await pickPicture(page, 0);
  ok('end alone warns', /start frame too/.test(await warning(page)) && await roles(page) === 'End');
  ok('references blocked by frames', await slots(page) === 'Start,Reference-', await slots(page));
  await page.click('.ref-slot[data-role=start]');
  await pickPicture(page, 1);
  ok('both frames', await roles(page) === 'Start,End');
  const frames = () => page.evaluate(() => [filmothy.withRole('start')[0].item, filmothy.withRole('end')[0].item]);
  const before = await frames();
  await page.click('.ref-chip .ref-role');
  await page.waitForTimeout(200);
  await shot(page, '22-role-menu');
  await page.click('.ref-menu .ref-opt >> nth=1');
  const swapped = await frames();
  ok('swap start and end', before[0] === swapped[1] && before[1] === swapped[0]);
  await page.click('.ref-chip .ref-role');
  ok('cannot mix in a reference', await page.$eval('.ref-menu .ref-opt:nth-child(3)', (option) => option.disabled));
  await page.keyboard.press('Escape');
  await startPrompt(page, '@');
  await page.waitForSelector('.at-none');
  ok('@ with frames explains', /@ is for references/.test(await page.textContent('.at-none')));
  await page.keyboard.press('Escape');
  await page.fill('#gen-prompt', 'frames here');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(700);
  const withFrames = lastAsked(/^frames here$/);
  ok('sent as frames', withFrames?.frame_images.map((frame) => frame.frame_type).join() === 'first_frame,last_frame'
    && !withFrames.input_references);
}

async function checkMentions(page) {
  await page.click('#add-gen');
  await chooseModel(page, 'grok');
  await startPrompt(page, 'The man from @');
  await page.waitForSelector('.at-cell');
  await page.waitForTimeout(300);
  await shot(page, '23-at');
  ok('@ lists the board', (await page.$$('.at-cell')).length === 3);
  await page.keyboard.type('hero');
  await page.waitForFunction(() => document.querySelectorAll('.at-cell').length === 1);
  ok('@ filters by caption', true);
  await page.keyboard.press('Enter');
  ok('@ inserts and attaches', await prompt(page) === 'The man from @Image1 ' && await roles(page) === 'Image 1', await prompt(page));
  await page.keyboard.type('rides @');
  await page.waitForSelector('.at-cell');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Enter');
  ok('second one', await prompt(page) === 'The man from @Image1 rides @Image2 ', await prompt(page));
  await page.keyboard.type('mail x@y and @nothingcalledthis');
  await page.waitForTimeout(250);
  ok('other @ left alone', !(await page.$('.at-menu')));
  const resolutions = await page.$$eval('#gen-opts select:nth-of-type(2) option', (options) => options.map((option) => option.value).join());
  ok('Grok: no 1080p with references', resolutions === '480p,720p');
  await shot(page, '24-refs');
  await page.keyboard.press('Enter');
  await page.waitForTimeout(700);
  const withReferences = lastAsked(/rides/);
  ok('grok naming, sent as references', withReferences?.prompt.startsWith('The man from <IMAGE_0> rides <IMAGE_1> mail x@y')
    && withReferences.input_references.length === 2 && !withReferences.frame_images, withReferences?.prompt);
}

async function checkRenumbering(page, hero, second) {
  await page.click('#add-gen');
  await page.fill('#gen-prompt', '');
  await chooseModel(page, 'veo 3.1 fast');
  await page.evaluate((ids) => filmothy.addRefs(ids.map((id) => filmothy.refFromItem(filmothy.items.get(id)))), [hero.id, second.id]);
  await page.fill('#gen-prompt', 'A @Image1 and @Image2 here');
  ok('Veo: 8 s with references', await page.evaluate(() => filmothy.gen.duration) === 8,
    await page.textContent('#gen-model .chip-price') + ' | ' + await page.getAttribute('#gen-go', 'title'));
  await shot(page, '27-price');
  await page.hover('.ref-chip');
  await page.click('.ref-chip .ref-x');
  ok('removing renumbers', await prompt(page) === 'A and @Image1 here', await prompt(page));
  await page.keyboard.press('End');
  await page.keyboard.type(' @Image4 ');
  ok('missing one is flagged', /@Image4 isn't attached/.test(await warning(page)));
  await page.keyboard.press('Enter');
  await page.waitForTimeout(200);
  ok('and not sent', !(await page.$eval('#gen', (panel) => panel.hidden)));
  await chooseModel(page, 'gen-4.5');
  ok('Gen-4.5 refuses references', /doesn't take references/.test(await warning(page)) && await slots(page) === 'Start-', await slots(page));
}

async function checkImageMode(page) {
  await page.click('#gen-mode-image');
  await waitForModel(page);
  await page.fill('#gen-prompt', 'paint @Image1');
  ok('image mode keeps them, with paperclip',
    await roles(page) === 'Image 1' && await page.isVisible('.gen-attach') && !(await page.$('.ref-slot')), await roles(page));
  await page.click('#gen-mode-video');
  await page.evaluate(() => {
    filmothy.gen.refs = [];
    filmothy.renderGenControls();
  });
  const itemCount = await page.evaluate(() => filmothy.items.size);
  await page.evaluate(pastePicture);
  await page.waitForFunction((count) => filmothy.items.size === count, itemCount + 1);
  ok('pasted image goes to the board, not attached', await roles(page) === '');
  ok('no upload for references', !(await page.$('#gen input[type=file]')));
  const refused = await request('POST', '/videos/generate', { prompt: 'x', references: [{ url: 'https://example.com/a.png' }] });
  ok('server takes board items only', refused.status === 400, refused.status);
  await page.click('#gen-close');
}

async function checkGeneratingAgain(page, hero) {
  const generateAgain = async () => {
    await page.evaluate(async () => {
      const { generations } = await filmothy.request('GET', `/api/boards/${filmothy.board.id}/generations`);
      filmothy.openGen(await filmothy.remake(generations.find((generation) => /rides/.test(generation.prompt))));
    });
    await page.waitForTimeout(300);
  };
  await generateAgain();
  ok('again: references stay references', await roles(page) === 'Image 1,Image 2', await roles(page));
  await page.click('#gen-close');
  await api('DELETE', '/items/' + hero.id);
  await generateAgain();
  ok('again, with one image gone', await roles(page) === 'Image 1' && /^The man from rides @Image1 mail/.test(await prompt(page))
    && /no longer on the board/.test(await page.textContent('#toast')), await prompt(page));
  await page.click('#gen-close');
}

async function checkFromToolbar(page, second, third) {
  await page.evaluate(() => filmothy.openGen({ mode: 'video', refs: [] }));
  await page.waitForTimeout(200);
  await chooseModel(page, 'wan');
  await page.evaluate((id) => filmothy.addRefs([filmothy.refFromItem(filmothy.items.get(id))]), second.id);
  await page.evaluate((id) => {
    filmothy.select(id);
    document.querySelector(`.item[data-id="${id}"] [title="Use in a video…"]`).click();
  }, third.id);
  ok('frames not offered next to references',
    await page.$$eval('.ref-menu .ref-opt', (options) => options.map((option) => +option.disabled).join()) === '1,1,0');
  await page.click('.ref-menu .ref-opt >> nth=2');
  await page.waitForTimeout(400);
  ok('added separately as a reference', await roles(page) === 'Image 1,Image 2', await roles(page));
}

// The server says its page is a new version: the open one reloads, once nobody's using it.
async function checkReloading(page) {
  let newVersion = 'new';
  await page.evaluate(() => {
    for (const node of document.querySelectorAll('.generating')) {
      if (!filmothy.isJobNode(node)) filmothy.deleteItem(node.closest('.item').dataset.id);
    }
    window.old = true;
    document.querySelector('#gen-prompt').value = 'half written';
  });
  await page.route('**/api/sync*', async (route) => {
    try {
      const response = await route.fetch(), json = await response.json();
      if (newVersion) json.ui = newVersion;
      await route.fulfill({ response, json });
    } catch {}   // (it was on its way as the page reloaded)
  });
  const changeBoard = async (times, ms) => {
    for (let i = 0; i < times; i++) {
      await api('POST', '/texts', { text: 'poke', x: 3000, y: 3000 });
      await page.waitForTimeout(ms).catch(() => {});
    }
  };
  await changeBoard(3, 400);
  await page.waitForFunction(() => /was updated/.test(document.querySelector('#toast').textContent));
  await page.waitForTimeout(400);
  ok('update waits while the panel is in use',
    await page.evaluate(() => window.old && document.querySelector('#gen-prompt').value === 'half written'));
  const loaded = page.waitForEvent('load');
  await page.evaluate(() => {
    filmothy.gen.refs = [];
    document.querySelector('#gen-prompt').value = '';
  });
  await changeBoard(2, 300);
  await loaded;
  newVersion = null;
  await page.waitForSelector('.item.video');
  ok('then reloads by itself', await page.evaluate(() => !window.old));
  await page.waitForTimeout(1500);
  ok('only once', await page.evaluate(() => performance.now() > 1500));
}

async function checkFullscreen(page, clip) {
  const video = itemSelector(clip.id);
  await page.evaluate((id) => {
    filmothy.setLocked(true);
    for (const node of document.querySelectorAll('.item.video, .generating')) if (node.dataset.id !== id) node.style.display = 'none';
  }, clip.id);
  await page.hover(video + ' .vid');
  await page.waitForTimeout(200);
  await shot(page, '25-video');
  await page.click(video + ' .vid-full');
  await page.waitForTimeout(900);
  ok('fullscreen, playing, with controls', await page.$eval(video + ' video', (player) =>
    document.fullscreenElement === player && !player.paused && player.controls && player.clientWidth === innerWidth));
  await shot(page, '26-full');
  await page.evaluate(() => document.exitFullscreen());
  await page.waitForTimeout(500);
  ok('back on the board', await page.$eval(video + ' video', (player) =>
    !document.fullscreenElement && !player.controls && player.clientWidth < 500));
}

run(async () => {
  await api('POST', '/api/boards', { name: 'four' });
  const hero = await upload('tall.png', { x: 0, y: 0, caption: 'hero' }), second = await upload('tall2.png', { x: 340, y: 0 });
  const clip = await upload('clip.mp4', { x: 700, y: 0 }), third = await upload('tall2.png', { x: 1200, y: 0 });
  const page = await newPage({ viewport: { width: 1300, height: 850 } }, 7000);
  await page.goto(boardUrl());
  await page.waitForSelector('.item.video');

  await checkFrames(page);
  await checkMentions(page);
  await checkRenumbering(page, hero, second);
  await checkImageMode(page);
  await checkGeneratingAgain(page, hero);
  await checkFromToolbar(page, second, third);
  await checkReloading(page);
  await checkFullscreen(page, clip);
  ok('no errors', !errors.length, errors);
});

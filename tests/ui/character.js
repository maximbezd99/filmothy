// Characters: the card, its window, undo, and generating one.
const { PHONE, api, errors, newPage, ok, openBoard, run, shot } = require('./browser');

const IMAGES = '**/api/images/generate';
const model = (id, name, aspect_ratios, cost) => ({
  id, name, aspect_ratios, created: 1, description: '', max_references: 0, min_references: 0,
  price: { per_image: cost, unit: 'image', unit_cost: cost },
});
const MODELS = [
  model('google/gemini-3.1-flash-image', 'Google: Nano', ['1:1', '16:9'], 0.04),
  model('x/wide', 'X: Wide', ['16:9'], 0.11),
  model('x/square', 'X: Square', ['1:1'], 0.01),
];

async function open(options) {
  const page = await newPage({ viewport: { width: 1280, height: 860 }, ...options });
  await page.route('**/api/images/models', (route) => route.fulfill({ json: MODELS }));
  await openBoard(page);
  return page;
}

const itemsOf = (page, kind) => page.evaluate((kind) => [...moodboard.items.values()].filter((it) => it.kind === kind), kind);
const characterOn = async (page) => (await itemsOf(page, 'character'))[0];

// The character, once `fits(it)`; null if that takes over 2 s.
async function until(page, fits) {
  for (let n = 0; n < 40; n++) {
    const it = await characterOn(page);
    if (it && fits(it.character)) return it;
    await page.waitForTimeout(50);
  }
  return null;
}

const waitForWindow = (page) => page.waitForSelector('.chr-modal .chr-tile');

async function edit(page) {
  await page.click('.chr-btn:has-text("Edit")');
  await waitForWindow(page);
}

async function checkChoosing(page) {
  await page.click('#add-character');
  await waitForWindow(page);
  ok('added, and its window opens', !!(await characterOn(page)) && (await page.$$('.chr-cat')).length === 59);
  await page.click('.chr-cat:has-text("Hairstyle")');
  await page.waitForTimeout(400);
  const { character } = await characterOn(page);
  await page.click('.chr-tile:nth-child(6)');
  const chosen = await until(page, (c) => c.traits.hairstyle.item !== character.traits.hairstyle.item);
  ok('an item chosen', !!chosen && (await page.$$('.chr-tile.on')).length === 1);
  await page.click('.chr-colors button[title^="purple"]');
  ok('its colour', !!(await until(page, (c) => c.traits.hairstyle.color === 'purple')));
  await page.fill('.chr-notes', 'one braid');
  await page.keyboard.press('Enter');
  ok('something added in words', !!(await until(page, (c) => c.note === 'one braid')));
  const off = await page.evaluate(() => {
    const box = (part) => document.querySelector('.chr-m-foot ' + part).getBoundingClientRect();
    const note = box('.chr-notes'), go = box('.chr-go'), main = box('.chr-go-main'), copy = box('.chr-copy');
    return [note.top - go.top, note.bottom - go.bottom, copy.top - main.top, copy.bottom - main.bottom];
  });
  ok('the footer lines up', off.every((px) => Math.abs(px) <= 1.5), off);
  await page.waitForTimeout(600);
  await shot(page, 'window');
}

async function checkSearchAndRandom(page) {
  await page.fill('.chr-find', 'gothic frock coat');
  await page.waitForTimeout(500);
  ok('search', (await page.$$('.chr-tile')).length > 0 && await page.evaluate(() => document.activeElement.className === 'chr-find'));
  await page.click('.chr-tile');
  const found = await until(page, (c) => c.traits.outerwear);
  ok('chosen from the search', !!found && (await page.inputValue('.chr-find')) === 'gothic frock coat');
  await shot(page, 'search');
  await page.click('.chr-modal .chr-styles button:has-text("Anime")');
  ok('style', !!(await until(page, (c) => c.style === 'anime')));
  await page.fill('.chr-notes', 'a scar');
  await page.click('.chr-modal .chr-pill:has-text("Randomize")');
  const many = await until(page, (c) => c.note === 'a scar' && Object.keys(c.traits).length > 9);
  ok('typed, then something else pressed: both are kept', !!many && (await page.inputValue('.chr-notes')) === 'a scar');
  ok('at random keeps the style', many?.character.style === 'anime');
  await page.waitForTimeout(400);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(600);
  ok('closed', !(await page.$('.chr-modal')));
}

async function checkCard(page) {
  await shot(page, 'card');
  const fit = await page.evaluate(() => {
    const card = document.querySelector('.chr'), box = card.getBoundingClientRect(), foot = card.querySelector('.chr-foot').getBoundingClientRect();
    return { ratio: box.height / box.width, foot: foot.bottom < box.bottom, whole: card.scrollHeight <= card.clientHeight + 1 };
  });
  ok('the card is as high as the board thinks', Math.abs(fit.ratio - 0.8) < 0.01 && fit.foot && fit.whole, fit);
  const random = JSON.stringify((await characterOn(page)).character);
  await page.keyboard.press('Control+z');
  ok('undone', !!(await until(page, (c) => c.traits.outerwear && Object.keys(c.traits).length === 10 && c.note === 'a scar')));
  await page.keyboard.press('Control+Shift+z');
  ok('redone', !!(await until(page, (c) => JSON.stringify(c) === random)));
  const pic = await (await page.$('.chr-pic')).boundingBox(), before = await characterOn(page);
  await page.mouse.move(pic.x + 5, pic.y + 5);
  await page.mouse.down();
  await page.mouse.move(pic.x + 65, pic.y + 5, { steps: 4 });
  await page.mouse.up();
  await page.waitForTimeout(400);
  ok('dragged by its pictures', (await characterOn(page)).x > before.x + 20);
  await page.dblclick('.chr-pic:nth-child(3)');
  await waitForWindow(page);
  ok('double click opens that category', !!(await page.$('.chr-modal .chr-cat.on')));
  await page.keyboard.press('Escape');
}

const waitForImages = async (page, n) => {
  await page.waitForFunction((n) => [...moodboard.items.values()].filter((it) => it.kind === 'image').length >= n, n);
  return itemsOf(page, 'image');
};

// From the card: in the sheet's shape, once for a double click, each where there's room.
async function checkGenerating(page) {
  const sent = [];
  await page.route(IMAGES, async (route) => {
    sent.push(route.request().postDataJSON());
    await new Promise((go) => setTimeout(go, 1500));
    await route.continue();
  });
  const says = await page.textContent('.chr .chr-go-more');
  ok('beneath the button: the model and its price', /^Nano.*\.04/.test(says) && (await page.textContent('.chr .chr-go-main')) === 'Generate', says);
  await page.dblclick('.chr .chr-go-main');
  await page.waitForSelector('.generating');
  await page.waitForTimeout(400);
  await shot(page, 'generating');
  const shown = await page.evaluate(() => {
    const all = document.querySelectorAll('.generating'), { offsetWidth: w, offsetHeight: h } = all[0];
    return {
      n: all.length, ratio: w / h, says: all[0].querySelector('.g-prompt').textContent,
      panel: !document.querySelector('#gen').hidden, selected: String(getSelection()),
    };
  });
  ok('no text selected by it', !shown.selected);
  const right = shown.n === 1 && Math.abs(shown.ratio - 16 / 9) < 0.02 && shown.says === 'Character · Anime' && !shown.panel;
  ok('a placeholder in its shape, that says who it is; no panel', right, shown);
  const [image] = await waitForImages(page, 1), card = await characterOn(page);
  ok('the picture lands beside it', image.x >= card.x + card.w, [image.x, card.x + card.w]);
  ok('its file has a random name', /^images\/gen-[0-9a-f]{16}\.\w+$/.test(image.file), image.file);
  const once = sent.length === 1 && sent[0].aspect_ratio === '16:9';
  ok('sent once, as 16:9, with the prompt for its style', once && JSON.parse(sent[0].prompt).rendering.medium.includes('anime'), sent.length);
  await checkModels(page, sent);
}

async function checkModels(page, sent) {
  const says = () => page.textContent('.chr .chr-go-more');
  await page.click('.chr .chr-go-more');
  await page.waitForSelector('.chr-menu .menu-item');
  await page.waitForTimeout(200);
  await shot(page, 'models');
  const names = await page.$$eval('.chr-menu .mi-name', (rows) => rows.map((row) => row.textContent));
  ok('only models that make this shape', names.join() === 'Nano,Wide', names);
  await page.click('.chr-menu .menu-item:has-text("Wide")');
  ok('another model: its price', /^Wide.*\.11/.test(await says()));
  await page.waitForTimeout(800);
  await page.click('.chr .chr-go-main');
  const [a, b] = await waitForImages(page, 2), apart = b.x >= a.x + a.w || b.y >= a.y + a.h || a.y >= b.y + b.h;
  ok('the next one with that model, where there’s room', sent[1]?.model === 'x/wide' && apart, [a, b].map((it) => [it.x, it.y, it.w, it.h]));
  await openBoard(page);
  await page.waitForFunction(() => /^Wide.*\.11/.test(document.querySelector('.chr .chr-go-more')?.textContent));
  ok('the model is remembered', true);
}

async function checkWindowMenu(page) {
  await edit(page);
  await page.click('.chr-modal .chr-go-more');
  await page.waitForSelector('.chr-menu .menu-item');
  await page.waitForTimeout(200);
  await shot(page, 'models-in-window');
  ok('a category with nothing chosen is struck through', await page.evaluate(() => {
    const none = [...document.querySelectorAll('.chr-cat')].filter((row) => row.querySelector('small').textContent === 'None');
    return none.length > 0 && none.every((row) => /gradient/.test(getComputedStyle(row.querySelector('.chr-cat-pic')).backgroundImage));
  }));
  ok('the menu is over the window', await page.evaluate(() => {
    const box = document.querySelector('.chr-open').getBoundingClientRect();
    return !!document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2)?.closest('.chr-menu');
  }));
  await page.keyboard.press('Escape');
  await page.waitForTimeout(100);
  ok('Escape closes the menu, not the window', !(await page.$('.chr-menu')) && !!(await page.$('.chr-modal')));
  await page.fill('.chr-notes', 'freckles');
  await page.keyboard.press('Escape');
  ok('typed, then Escape: it’s kept', !!(await until(page, (c) => c.note === 'freckles')) && !(await page.$('.chr-modal')));
  await edit(page);
  ok('and it’s there again', (await page.inputValue('.chr-notes')) === 'freckles');
}

async function checkPanel(page) {
  await page.fill('.chr-notes', 'a silver tooth');
  await page.click('.chr-modal .chr-go-more');
  await page.click('.chr-menu .chr-open');
  await page.waitForSelector('#gen-prompt.written');
  await page.waitForTimeout(1900);
  const panel = await page.evaluate(() => {
    const box = document.querySelector('#gen-prompt');
    return {
      selected: box.selectionEnd - box.selectionStart, top: box.scrollTop, tinted: box.classList.contains('written'),
      focused: document.activeElement === box, shape: document.querySelector('#gen-aspects .on')?.title,
      note: JSON.parse(box.value).user_direction, window: !!document.querySelector('.chr-modal'),
    };
  });
  const expected = { selected: 0, top: 0, tinted: false, focused: true, shape: '16:9', note: 'a silver tooth', window: false };
  ok('open in the generator: the prompt, not selected, from its start', JSON.stringify(panel) === JSON.stringify(expected), panel);
  await shot(page, 'generate');
  await page.click('#gen-close');
}

async function checkPhone(page) {
  await page.waitForSelector('.chr-btn', { state: 'attached' });
  await page.evaluate(() => moodboard.setLocked(false));
  await page.evaluate(() => [...document.querySelectorAll('.chr-btn')].find((b) => b.textContent === 'Edit').click());
  await waitForWindow(page);
  await page.waitForTimeout(700);
  await shot(page, 'phone');
  const { name, inside } = await page.evaluate(() => {
    const label = document.querySelector('.chr-m-foot .chr-model'), box = document.querySelector('.chr-modal');
    label.textContent = 'Nano Banana Pro Preview';
    return {
      name: label.scrollWidth <= label.clientWidth + 1,
      inside: box.scrollWidth <= box.clientWidth && box.getBoundingClientRect().bottom <= innerHeight,
    };
  });
  ok('phone: the model’s name is whole', name);
  ok('phone: nothing sticks out', inside);
}

run(async () => {
  await api('POST', '/api/create', { name: 'cast' });
  const page = await open();
  await checkChoosing(page);
  await checkSearchAndRandom(page);
  await checkCard(page);
  await checkGenerating(page);
  await checkWindowMenu(page);
  await checkPanel(page);
  const dark = await open({ colorScheme: 'dark' });
  await dark.waitForSelector('.chr-pic img');
  await dark.waitForTimeout(500);
  await shot(dark, 'dark');
  await checkPhone(await open(PHONE));
  ok('no errors', !errors.length, errors.join());
});

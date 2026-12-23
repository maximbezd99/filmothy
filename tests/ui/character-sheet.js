// How a character's sheet is made: styles, the user's own too, and formats.
const { api, errors, ok, run, shot } = require('./browser');
const { open, until, waitForImages, waitForWindow } = require('./character-kit');

const styleSaid = (page) => page.$eval('.chr-cat small', (name) => name.textContent);
const typeStyle = async (page, name, words) => { await page.fill('.chr-form input', name); await page.fill('.chr-form textarea', words); };

// One of the user's own: made, changed, found again in another window, taken away.
async function checkOwnStyle(page, other) {
  await page.click('.chr .chr-chip');
  await waitForWindow(page);
  await page.click('.chr-style.new');
  ok('a style needs a name and a description', await page.isDisabled('.chr-form .btn.dark'));
  await typeStyle(page, 'Ink', 'loose lines');
  await page.keyboard.press('Escape');
  ok('Escape leaves the form, not the window', !!(await page.$('.chr-modal .chr-styles')) && !(await page.$('.chr-form')));
  await page.click('.chr-style.new');
  await typeStyle(page, 'Ink', 'loose lines on rough paper');
  await page.waitForTimeout(200);
  await shot(page, 'style-form');
  await page.click('.chr-form .btn.dark');
  const inked = await until(page, (c) => !['photorealism', 'anime'].includes(c.style)), id = inked?.character.style;
  await page.waitForSelector('.chr-style.on:has-text("Ink")');
  ok('a style in the user’s words: made, and chosen', !!id && (await styleSaid(page)) === 'Ink');
  await page.waitForTimeout(200);
  await shot(page, 'styles');
  await page.click('.chr-style-edit');
  await page.fill('.chr-form input', 'Wash');
  await page.keyboard.press('Enter');
  await page.waitForSelector('.chr-style.on:has-text("Wash")');
  ok('renamed: said on the left', (await styleSaid(page)) === 'Wash');
  await other.waitForFunction(() => document.querySelector('.chr .chr-chip')?.textContent === 'Wash');
  ok('and on its card in other windows', true);
  await page.click('.chr-style-edit');
  await page.click('.chr-form .btn.danger');
  await until(page, (c) => c.style === 'photorealism');
  await page.waitForSelector('.chr-style.on:has-text("Photorealism")');
  ok('deleted: gone, and the first style instead', !(await page.$('.chr-style:has-text("Wash")')) && (await page.$$('.chr-style')).length === 3);
  await page.keyboard.press('Escape');
  for (let n = 0; n < 2; n++) await page.keyboard.press('Control+z');
  await until(page, (c) => c.style === id);
  await page.waitForFunction((id) => filmothy.board.styles.some((s) => s.id === id && !s.removed), id);
  ok('undone: it’s back', true);
}

async function checkFormats(page) {
  await page.click('.chr .chr-chip:nth-of-type(2)');
  await page.waitForSelector('.chr-formats');
  const says = await page.$$eval('.chr-formats .chr-tile', (all) => all.map((tile) => tile.textContent));
  const drawn = (await page.$$('.chr-formats svg')).length;
  ok('formats, each with its shape and a drawing', says.length === 6 && drawn === 6 && says.every((s) => /\d:\d+$/.test(s)), says);
  await page.waitForTimeout(300);
  await shot(page, 'formats');
  await page.click('.chr-formats .chr-tile:has-text("Portrait1:1")');
  ok('a format chosen', !!(await until(page, (c) => c.format === 'portrait')) && (await page.$$('.chr-tile.on')).length === 1);
  await page.click('.chr-modal .chr-go-more');
  await page.waitForSelector('.chr-menu .menu-item');
  const names = await page.$$eval('.chr-menu .mi-name', (rows) => rows.map((row) => row.textContent));
  ok('the models that make its shape', names.join() === 'Nano,Square', names);
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  ok('said on the card', (await page.textContent('.chr .chr-chip:nth-of-type(2)')) === 'Portrait');
  await page.click('.chr .chr-go-main');
  const [image] = await waitForImages(page, 1);
  ok('generated in that shape', image.w === 360, image.w);
  await page.evaluate((id) => fetch(`/api/boards/${filmothy.board.id}/items/${id}`, { method: 'DELETE' }), image.id);
  await page.waitForFunction((id) => !filmothy.items.has(id), image.id);
  await page.keyboard.press('Control+z');
}

run(async () => {
  await api('POST', '/api/boards', { name: 'sheets' });
  await api('POST', '/characters', { x: 0, y: 0 });
  const page = await open(), other = await open();
  await checkOwnStyle(page, other);
  await checkFormats(page);
  ok('no errors', !errors.length, errors.join());
});

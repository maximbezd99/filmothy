// The trash: what's deleted from a board is seen and put back from its window, deleted boards from the home screen's.
const { api, errors, newPage, ok, openBoard, run, shot, upload, wait, PHONE } = require('./browser');
const { png } = require('./seed');

const rows = (page) => page.$$eval('.trash-row', (all) => all.map((r) => ({
  title: r.querySelector('.trash-title').textContent, meta: r.querySelector('.trash-meta').textContent,
  picture: !!r.querySelector('img'),
})));
const waitForRows = (page, count) => page.waitForFunction((n) => document.querySelectorAll('.trash-row').length === n, count);
const restoreFirst = (page) => page.click('.trash-row >> nth=0 >> text=Restore');
const loaded = (page) => page.waitForFunction(() => {
  const all = [...document.querySelectorAll('.trash-thumb img')];
  return all.length && all.every((i) => i.complete && i.naturalWidth > 0);
});

async function checkItems(page) {
  const other = await api('POST', '/api/pages', { name: 'Second' });
  const text = await api('POST', '/api/texts', { text: 'A line to lose', x: 0, y: 0 });
  const picture = await upload('pic.png', { x: 400, y: 0, caption: 'The harbour' }, png(600, 400, () => 120));
  const away = await api('POST', '/api/texts', { text: 'On the second page', x: 0, y: 0, page: 'Second' });
  await page.waitForFunction((id) => filmothy.all.has(id), away.id);
  await page.click('#trash-btn');
  await page.waitForSelector('.trash-none');
  await page.waitForFunction(() => /Nothing was deleted/.test(document.querySelector('.trash-none')?.textContent));
  ok('empty: it says so', true);

  await api('DELETE', '/api/items/' + text.id);
  await waitForRows(page, 1);
  await api('DELETE', '/api/items/' + picture.id);
  await api('DELETE', '/api/items/' + away.id);
  await waitForRows(page, 3);
  const [first, second, third] = await rows(page);
  ok('what’s deleted while it’s open comes in at once, the latest first',
    first.title === 'On the second page' && second.title === 'The harbour' && third.title === 'A line to lose', [first, second, third]);
  ok('since when, and how long it has left', /Deleted just now · 7 days left/.test(first.meta), first.meta);
  await loaded(page);
  ok('a picture is shown, a text has none', second.picture && !third.picture);
  await shot(page, '01-items');

  await restoreFirst(page);
  await waitForRows(page, 2);
  const said = await page.textContent('#toast');
  ok('on another page: it says which', said === 'Restored on “Second”', said);
  await restoreFirst(page);
  await waitForRows(page, 1);
  const back = await page.evaluate((id) => { const i = filmothy.items.get(id); return i && [i.x, i.y, i.caption]; }, picture.id);
  ok('it’s back where it was', JSON.stringify(back) === JSON.stringify([400, 0, 'The harbour']), back);

  await page.evaluate(() => filmothy.setLocked(true));
  await restoreFirst(page);
  await wait(300);
  ok('locked: nothing is put back', (await rows(page)).length === 1 && /Unlock/.test(await page.textContent('#toast')));
  await page.evaluate(() => filmothy.setLocked(false));
  await page.keyboard.press('Escape');

  await page.click('.undo-btn >> nth=0');
  await page.waitForFunction((id) => !filmothy.items.has(id), picture.id);
  await page.click('.undo-btn >> nth=1');
  await page.waitForFunction((id) => filmothy.items.has(id), picture.id);
  ok('putting it back can be undone and redone', true);
  return other;
}

const pressIn = (page, text) => page.click(`.trash-head >> text="${text}"`);
const noteOf = (page) => page.textContent('.trash-note span');

async function checkEmptying(page) {
  const { id } = await api('POST', '/api/texts', { text: 'Another', x: 0, y: 900 });
  await page.click('#trash-btn');
  await waitForRows(page, 1);
  await pressIn(page, 'Empty trash');
  const asked = await noteOf(page);
  await shot(page, '04-empty');
  await api('DELETE', '/api/items/' + id);
  await waitForRows(page, 2);
  const now = await noteOf(page);
  ok('it asks first, and keeps count meanwhile', /^Erase 1 item for good/.test(asked) && /^Erase 2 items for good/.test(now), [asked, now]);
  await pressIn(page, 'Cancel');
  await wait(300);
  ok('cancelled: nothing is erased', (await rows(page)).length === 2 && /^Erased 7 days/.test(await noteOf(page)));
  await page.evaluate(() => filmothy.setLocked(true));
  await pressIn(page, 'Empty trash');
  await pressIn(page, 'Erase');
  await wait(300);
  ok('locked: nothing is erased', (await rows(page)).length === 2);
  await page.evaluate(() => filmothy.setLocked(false));
  await pressIn(page, 'Empty trash');
  await pressIn(page, 'Erase');
  await waitForRows(page, 0);
  ok('emptied, with no button left to do it again', !(await page.isVisible('.trash-head >> text="Empty trash"')));
  await page.keyboard.press('Escape');
  await api('DELETE', '/api/items/' + (await api('POST', '/api/texts', { text: 'One more', x: 0, y: 900 })).id);
}

async function checkBoards(page) {
  await page.click('#trash-btn');
  await page.waitForSelector('.trash-row');
  await api('POST', '/api/close');
  await page.waitForFunction(() => !document.querySelector('.trash-modal') && !document.querySelector('#home').hidden);
  ok('the window closes with its board', true);

  await page.hover('#cards .card');
  await page.click('.card-act.del');
  const about = await page.textContent('.modal-sub');
  ok('deleting a board says how long it’s kept', /for 7 days/.test(about), about);
  await page.click('.btn.danger-solid');
  await page.waitForSelector('#home-empty:not([hidden])');
  await page.click('#boards-trash-btn');
  await waitForRows(page, 1);
  const [gone] = await rows(page);
  ok('the only board, deleted, is found in the trash', gone.title === 'bin' && /^2 items · Deleted just now · 7 days left$/.test(gone.meta), gone);
  await loaded(page);
  await shot(page, '02-boards');
  await restoreFirst(page);
  await waitForRows(page, 0);
  await page.keyboard.press('Escape');
  await page.waitForSelector('#cards .card');
  ok('and put back', (await page.textContent('.card-name')) === 'bin');
}

async function checkPhone() {
  const page = await newPage(PHONE);
  await api('POST', '/api/open', { name: 'bin' });
  await openBoard(page);
  await page.waitForFunction(() => filmothy.board);
  await page.tap('#trash-btn');
  await page.waitForSelector('.trash-row');
  const fits = await page.evaluate(() => {
    const over = [...document.querySelectorAll('.trash-modal, .trash-row, .trash-row .btn')].filter((e) => {
      const b = e.getBoundingClientRect();
      return b.left < 0 || b.right > innerWidth;
    });
    const a = document.querySelector('.topbar').getBoundingClientRect(), b = document.querySelector('.corner').getBoundingClientRect();
    return !over.length && a.right <= b.left;
  });
  ok('it fits a phone', fits);
  await shot(page, '03-phone');
}

run(async () => {
  await api('POST', '/api/create', { name: 'bin' });
  const page = await newPage({ viewport: { width: 1200, height: 800 } });
  await openBoard(page);
  await page.waitForFunction(() => filmothy.board);
  await checkItems(page);
  await checkEmptying(page);
  await checkBoards(page);
  await checkPhone();
  ok('no errors in the page', !errors.length, errors);
});

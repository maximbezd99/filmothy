// The same item on several pages of a board: in the page, over MCP and over the API.
const fs = require('fs');
const { api, edit, errors, itemSelector, mcp, newPage, ok, openBoard, request, run, shot, upload } = require('./browser');

const WINDOWS = [
  [360, 780], [390, 844], [600, 780], [641, 780], [700, 700], [700, 701], [1280, 701], [870, 640], [960, 700], [1280, 800],
  [1440, 900], [1920, 1080], [1300, 560], [844, 390],
];

// What's wrong with where the add bar is, and lock, undo and redo (under it, where they aren't in the zoom bar).
function misplacedBars() {
  const boxOf = (selector) => {
    const box = filmothy.$(selector)?.getBoundingClientRect();
    return box?.width ? box : null;
  };
  const wrong = [];
  for (const bar of ['#dock', '#edits']) {
    const a = boxOf(bar);
    if (!a) continue;
    const overlaps = (b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
    if (a.left < 0 || a.top < 0 || a.right > innerWidth || a.bottom > innerHeight) wrong.push(bar + ' outside');
    for (const other of ['.float.zoom', '.corner', '.topbar', '#dock']) {
      if (other !== bar && boxOf(other) && overlaps(boxOf(other))) wrong.push(`${bar} over ${other}`);
    }
  }
  if (!['#lock-btn', '.undo-btn'].every((selector) => filmothy.$(selector)?.getBoundingClientRect().width > 0)) {
    wrong.push('lock or undo not shown');
  }
  return wrong.join(', ');
}

const board = () => api('GET', '');
const countFiles = () => fs.readdirSync(process.env.LIBRARY + '/six/images').length;
const goTo = (page, id) => page.evaluate((id) => filmothy.showPage(id), id);
const deleteItem = (page, id) => page.evaluate((id) => filmothy.deleteItem(id), id);
const waitForCount = (page, count) => page.waitForFunction((n) => filmothy.items.size === n, count);
const undo = (page) => page.click('.undo-btn >> nth=0'), redo = (page) => page.click('.undo-btn >> nth=1');

async function moveMenuText(page, id) {
  await page.evaluate((id) => {
    filmothy.closePopover();
    filmothy.select(id);
    document.querySelector(`.item[data-id="${id}"] .pg-move-btn`).click();
  }, id);
  await page.waitForSelector('.pg-menu');
  const text = await page.textContent('.pg-menu');
  await page.evaluate(() => filmothy.closePopover());
  return text;
}

// -> the picture as it is on Moods, the one item left there.
async function checkAddingFromAnotherPage(page, moods, picture, video) {
  await goTo(page, moods.id);
  await page.waitForTimeout(500);
  await page.click('#add-ref');
  await page.waitForSelector('.ref-pick-cell');
  await page.waitForTimeout(400);
  ok('offers everything', (await page.$$('.ref-pick-cell')).length === 3);
  for (let k = 0; k < 3; k++) await page.click(`.ref-pick-cell >> nth=${k}`);
  await shot(page, '40-pick');
  await page.click('.ref-foot .dark');
  await waitForCount(page, 3);
  await page.waitForTimeout(400);
  await shot(page, '41-added');
  const { items } = await board();
  const onMoods = (test) => items.find((item) => item.page === moods.id && test(item));
  const pictureRef = onMoods((item) => item.file === picture.file), videoRef = onMoods((item) => item.file === video.file);
  ok('on this page too, one file', pictureRef && videoRef && countFiles() === 1);
  await undo(page);
  await waitForCount(page, 0);
  await redo(page);
  await waitForCount(page, 3);
  ok('undo and redo as one', true);

  await deleteItem(page, videoRef.id);
  await waitForCount(page, 2);
  await deleteItem(page, onMoods((item) => item.kind === 'text').id);
  await waitForCount(page, 1);
  await page.click('#add-ref');
  await page.waitForSelector('.ref-pick-here');
  ok('already here: not offered', (await page.$$('.ref-pick-cell:disabled')).length === 1);
  await page.keyboard.press('Escape');
  await page.setViewportSize({ width: 390, height: 780 });
  await page.waitForTimeout(300);
  await shot(page, '42-phone');
  return pictureRef;
}

async function checkBarsFit(page) {
  const misplaced = [];
  for (const [width, height] of WINDOWS) {
    await page.setViewportSize({ width, height });
    await page.waitForTimeout(80);
    const wrong = await page.evaluate(misplacedBars);
    if (wrong) misplaced.push(`${width}x${height}: ${wrong}`);
  }
  ok('the add bar (and lock, undo, redo) in the window, clear of the zoom, the corner buttons, the board name and each other',
    !misplaced.length, misplaced.join('; '));
  await page.setViewportSize({ width: 1200, height: 800 });
}

async function checkSharedEdits(page, picture, pictureRef) {
  const changed = await edit({ op: 'update', items: [pictureRef.id], caption: 'shared cap', add_tags: ['t1'], priority: 'disabled' },
    { op: 'move', items: [pictureRef.id], to: { x: 700, y: pictureRef.y } });
  const full = await mcp('get_items', { items: [pictureRef.id] });
  ok('MCP: says where else', new RegExp(`also on: Default #${picture.n}\\b`).test(full), [changed, full]);
  await page.waitForSelector(itemSelector(picture.id) + '.lb-disabled');
  ok('change from the other page is seen live', await page.evaluate((id) => {
    const item = filmothy.items.get(id);
    return item.caption === 'shared cap' && item.x !== 700 && item.tags.length === 1;
  }, picture.id));
  await page.evaluate((id) => filmothy.changeItem(id, 'Enable', { priority: 'default' }), picture.id);
  await page.waitForTimeout(300);
  ok('and back', ((await api('GET', '/items/' + pictureRef.id)).priority || 'default') === 'default');
}

async function checkPickers(page, pictureRef) {
  await page.evaluate(() => filmothy.openGen({ mode: 'image' }));
  await page.waitForFunction(() => filmothy.modelInfo(filmothy.gen.model));
  await page.click('#gen-prompt');
  await page.keyboard.type('@');
  await page.waitForSelector('.at-cell');
  ok('@ lists it once', (await page.$$('.at-cell')).length === 1);
  await page.click('.at-cell');
  await page.evaluate((item) => filmothy.addRefs([filmothy.refFromItem(item)]), pictureRef);
  ok('attached once', await page.evaluate(() => filmothy.gen.refs.length === 1));
  await page.evaluate(() => {
    filmothy.gen.refs = [];
    filmothy.$('#gen-prompt').value = '';
  });
  await page.click('#gen-close');
}

async function checkShowingTheOriginal(page, moods, film, picture, pictureRef) {
  await goTo(page, moods.id);
  await page.waitForSelector(itemSelector(pictureRef.id));
  const showOriginal = itemSelector(pictureRef.id) + ' .pg-move-btn';
  await page.evaluate((id) => filmothy.select(id), pictureRef.id);
  ok('reference: show original', /^Show original \(on “Default”\)/.test(await page.getAttribute(showOriginal, 'title')));
  await page.hover(showOriginal);
  await page.waitForTimeout(400);
  ok('no move menu on a reference', !(await page.$('.pg-menu')));
  await shot(page, '43-ref');
  await edit({ op: 'move', items: [picture.id], to: { page: 'Film' } });
  await page.waitForFunction((button) => /Film/.test(document.querySelector(button).title), showOriginal);
  ok('original moved: the reference follows, live',
    await page.$eval(itemSelector(pictureRef.id) + ' img', (img) => img.naturalWidth > 0));
  await page.click(showOriginal);
  await page.waitForFunction((id) => filmothy.selectedId === id, picture.id);
  ok('goes to it on its new page', await page.evaluate((id) => filmothy.currentPage === id, film.id));
  ok('MCP: original', /also on: Film #/.test(await mcp('get_items', { items: [pictureRef.id] })));
  ok('MCP: a reference is not moved', /can't be moved/.test((await edit({ op: 'move', items: [pictureRef.id], to: { page: 'Default' } })).error));
}

async function checkRemovingHere(page, moods, picture, pictureRef) {
  await edit({ op: 'move', items: [picture.id], to: { page: 'Default' } });
  await goTo(page, moods.id);
  await page.waitForSelector(itemSelector(pictureRef.id));
  await page.waitForTimeout(300);
  await deleteItem(page, pictureRef.id);
  await page.waitForFunction(() => /Still on “Default”/.test(filmothy.$('#toast').textContent));
  ok('removed here only', countFiles() === 1 && (await board()).items.length === 2);
  await undo(page);
  await page.waitForSelector(itemSelector(pictureRef.id));
  ok('undo puts it back', (await board()).items.length === 3);
  await goTo(page, 'default');
  await page.waitForSelector(itemSelector(picture.id));
  await page.waitForTimeout(700);
}

async function checkMenuAfterZooming(page) {
  const [stays, goes] = await page.evaluate(async () => {
    const wait = (ms) => new Promise((done) => setTimeout(done, ms)), { view } = filmothy;
    const zoomBy = (k) => filmothy.zoomAt(300, 300, view.s * k);
    zoomBy(.8);
    await wait(50);
    filmothy.$('.page-btn').click();
    await wait(400);
    const open = !!document.querySelector('.pg-menu');
    zoomBy(1.25);
    await wait(50);
    return [open, !document.querySelector('.pg-menu')];
  });
  ok('a menu opened right after zooming stays; zooming again closes it', stays && goes, [stays, goes]);
}

async function checkNamingAPage(page, picture) {
  await page.click('.page-btn');
  await page.click('.pg-add');
  await page.keyboard.type('Half');
  await api('PATCH', '/items/' + picture.id, { caption: 'changed meanwhile' });
  await page.waitForFunction((id) => filmothy.all.get(id).caption === 'changed meanwhile', picture.id);
  await page.waitForTimeout(200);
  const typed = await page.$eval('.pg-input', (input) => input.value), before = (await board()).pages.length;
  await page.keyboard.type(' done');
  await page.keyboard.press('Enter');
  await page.waitForFunction((count) => filmothy.board.pages.length === count, before + 1);
  const { pages } = await board();
  ok('a change from elsewhere while a page is named: typing goes on, no page half named',
    typed === 'Half' && before === 3 && pages.at(-1).name === 'Half done', [typed, before, pages.map((p) => p.name)]);
  await api('DELETE', '/pages/' + pages.at(-1).id);
  await page.waitForFunction((count) => filmothy.board.pages.length === count, before);
}

async function checkCurrentPageInMenu(page, picture) {
  const added = [];
  for (let k = 0; k < 24; k++) added.push(await api('POST', '/pages', { name: 'Page ' + k }));
  await page.waitForFunction((id) => filmothy.board.pages.some((p) => p.id === id), added.at(-1).id);
  // How far the current page is from the middle of the list, and whether all of it shows.
  const openOn = async (id) => {
    await goTo(page, id);
    await page.click('.page-btn');
    return page.evaluate(() => {
      const list = document.querySelector('.pg-list'), l = list.getBoundingClientRect(), r = list.querySelector('.on').getBoundingClientRect();
      return { off: Math.abs(r.top + r.bottom - l.top - l.bottom) / 2, whole: r.top >= l.top - 1 && r.bottom <= l.bottom + 1, scrolled: list.scrollTop };
    });
  };
  const middle = await openOn(added[12].id);
  ok('the menu opens with the current page in the middle', middle.off <= 1 && middle.scrolled > 0, middle);
  await shot(page, '44-current-page');
  await page.$eval('.pg-list', (list) => { list.scrollTop = 100; });
  await api('PATCH', '/items/' + picture.id, { caption: 'changed below the menu' });
  await page.waitForFunction((id) => filmothy.all.get(id).caption === 'changed below the menu', picture.id);
  await page.waitForTimeout(200);
  await page.hover('.pg-row:has-text("Page 3")');
  await page.click('.pg-row:has-text("Page 3") .pg-act.del');
  ok('and stays where it was scrolled to', await page.$eval('.pg-list', (list) => list.scrollTop) === 100);
  await page.keyboard.press('Escape');
  const last = await openOn(added.at(-1).id);
  ok('the last page shows whole', last.whole, last);
  await page.keyboard.press('Escape');
  const first = await openOn('default');
  ok('the first one too', first.whole && first.scrolled === 0, first);
  await page.keyboard.press('Escape');
  for (const { id } of added) await api('DELETE', '/pages/' + id);
  await page.waitForFunction(() => filmothy.board.pages.length === 3);
}

async function checkApiAndMcp(picture, video) {
  const show = (where) => request('POST', `/items/${picture.id}/show`, where);
  ok('API: again on the same page', (await show({ page: 'Moods' })).status === 400);
  ok('API: unknown page', (await show({ page: 'x' })).status === 400);
  const onFilm = await (await show({ page: 'Film', x: 10, y: 20, w: 99 })).json();
  ok('API: with a place', onFilm.x === 10 && onFilm.w === 99 && onFilm.also_on.length === 2);
  const shown = await edit({ op: 'show', items: [video.id], to: { page: 'Film' } });
  ok('MCP: show', new RegExp(`on Film too, .*: #\\d+ \\(of #${video.n}\\)`).test(shown), shown);
  ok('MCP: needs a page', /edit 1 \(show\)/.test((await edit({ op: 'show', items: [video.id] })).error));
  ok('MCP: get_items', /^1 image, 1 video on Film/.test(await mcp('get_items', { page: 'Film' })));
  const deleted = await edit({ op: 'delete', items: [onFilm.id] });
  ok('MCP: still on', /still there: #\d+ on Default, #\d+ on Moods \(the same as #\d+\)/.test(deleted), deleted);
  const imageModels = await mcp('list_models', { kind: 'image', references: true });
  ok('MCP: image models', /references?/.test(imageModels), imageModels);
  ok('MCP: video limits', /grok.*references \(then 480p 720p/.test(await mcp('list_models', { kind: 'video' })));
  ok('MCP: dismiss unknown', /edit 1 \(dismiss\).*no such generation/.test((await edit({ op: 'dismiss', generation: 'x' })).error));
  const docs = await api('GET', '/openapi.json');
  ok('API docs', docs.paths['/api/boards/{board}/items/{id}/show'] && JSON.stringify(docs.components.schemas).includes('also_on'));
  ok('counted once', (await api('GET', '/api/boards'))[0].count === 2);
}

run(async () => {
  await api('POST', '/api/boards', { name: 'six' });
  const moods = await api('POST', '/pages', { name: 'Moods' }), film = await api('POST', '/pages', { name: 'Film' });
  const picture = await upload('tall.png', { page: 'Default' }), video = await upload('clip.mp4', { page: 'Default' });
  ok('setup', picture.id && video.id, picture.id ? '' : picture);

  const page = await newPage({ viewport: { width: 1200, height: 800 } }, 7000);
  await openBoard(page);
  await page.waitForSelector(itemSelector(picture.id));
  await page.waitForTimeout(500);

  const text = await api('POST', '/texts', { text: 'a note about light', page: 'Default' });
  ok('move menu is only that', await moveMenuText(page, picture.id) === 'Move to pageMoodsFilm');
  const pictureRef = await checkAddingFromAnotherPage(page, moods, picture, video);
  await checkBarsFit(page);
  await goTo(page, 'default');
  await page.waitForTimeout(500);
  ok('moves only where it is not', await moveMenuText(page, picture.id) === 'Move to pageMoodsHas a referenceFilm');
  await api('DELETE', '/items/' + text.id);
  await checkSharedEdits(page, picture, pictureRef);
  await checkPickers(page, pictureRef);
  await checkShowingTheOriginal(page, moods, film, picture, pictureRef);
  await checkRemovingHere(page, moods, picture, pictureRef);
  await checkMenuAfterZooming(page);
  await checkNamingAPage(page, picture);
  await checkCurrentPageInMenu(page, picture);
  await checkApiAndMcp(picture, video);
  ok('no errors', !errors.length, errors);
});

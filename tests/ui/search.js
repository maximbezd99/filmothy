// Search in the page: `/` opens it, results in two lists, Enter or a click shows the item
// (on its page; a video at the moment that matched), one row for a thing on several pages.
const { api, errors, newPage, ok, openBoard, run, shot, upload, wait } = require('./browser');

async function waitTillSearchable(count) {
  for (let i = 0; i < 200; i++) {
    const status = await api('GET', '/api/search');
    if (status.items === count && status.searchable === count && !status.to_go) return;
    await wait(50);
  }
}

// Each heading as '# …', each row as what it says of where it is, with ' *' if it's picked.
function listRows() {
  return [...document.querySelectorAll('#search-list .search-head, #search-list .search-row')].map((row) => {
    if (row.classList.contains('search-head')) return '# ' + row.textContent;
    return row.querySelector('.search-where').textContent + (row.classList.contains('picked') ? ' *' : '');
  });
}

run(async () => {
  await api('POST', '/api/create', { name: 's' });
  await api('POST', '/api/pages', { name: 'Clips' });
  const fox = await api('POST', '/api/texts', { text: 'a red fox asleep in the snow', page: 'Clips', x: 0, y: 0 });
  await api('POST', '/api/texts', { text: 'a quiet harbour at dawn', x: 0, y: 0 });
  await api('POST', `/api/items/${fox.id}/show`, { page: 'Default', x: 0, y: 300 });
  const video = await upload('shots.mp4', { page: 'Clips', x: 600, y: 0 });
  await waitTillSearchable(4);
  ok('the board is searchable', (await api('GET', '/api/search')).searchable === 4);

  const page = await newPage({ viewport: { width: 1300, height: 800 } }, 6000);
  await openBoard(page);
  await page.waitForFunction(() => moodboard.items.size === 2);
  const isReadyToType = () => page.evaluate(() => {
    const { box, input } = moodboard.search;
    return !box.hidden && document.activeElement === input;
  });

  await page.keyboard.press('/');
  ok('/ opens it, ready to type', await isReadyToType());
  await page.keyboard.type('fox in the snow');
  await page.waitForSelector('.search-row');
  const rows = await page.evaluate(listRows);
  ok('pictures and texts, each under its own heading', rows[0] === '# Images and videos' && rows.includes('# Texts'), rows);
  const columns = await page.$$eval('.search-col', (found) => found.map((column) => Math.round(column.getBoundingClientRect().left)));
  ok('side by side: pictures left, texts right', columns.length === 2 && columns[1] > columns[0] + 300, columns);
  ok('a thing on two pages is one row, with both',
    rows.filter((row) => /^Text/.test(row)).length === 2 && rows.some((row) => /^Text · (Default, Clips|Clips, Default)/.test(row)), rows);
  await shot(page, '1-results');
  await api('PATCH', '/api/items/' + fox.id, { x: 20 });
  await page.waitForFunction((id) => moodboard.all.get(id).x === 20, fox.id);
  const still = [await isReadyToType(), await page.inputValue('#search-input'), (await page.evaluate(listRows)).length];
  ok('a change from elsewhere leaves it open, as it was', still.join() === ['true', 'fox in the snow', rows.length].join(), still);

  const foxAt = await page.evaluate(() =>
    moodboard.search.results.findIndex((hit) => moodboard.all.get(hit.id)?.text?.includes('fox')));
  for (let i = 0; i < foxAt; i++) await page.keyboard.press('ArrowDown');
  const picked = await page.evaluate(() => [moodboard.search.at, +document.querySelector('.search-row.picked')?.dataset.at]);
  ok('arrow keys pick', picked[0] === foxAt && picked[1] === foxAt, [picked, foxAt]);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(500);
  const pageShown = () => page.evaluate(() => moodboard.pageName(moodboard.currentPage));
  const shown = [await pageShown(), await page.evaluate(() => moodboard.items.get(moodboard.selectedId)?.text)];
  ok('Enter: the one on this page, no page change', shown[0] === 'Default' && /fox/.test(shown[1]), shown);

  const [videoAt, hit] = await page.evaluate((id) => {
    const at = moodboard.search.results.findIndex((hit) => hit.id === id);
    return [at, moodboard.search.results[at]];
  }, video.id);
  await page.click(`.search-row[data-at="${videoAt}"]`);
  await page.waitForFunction((id) => moodboard.selectedId === id, video.id);
  await page.waitForFunction((moment) => {
    const player = moodboard.nodes.get(moodboard.selectedId)?.querySelector('video');
    return player && Math.abs(player.currentTime - moment) < 0.05;
  }, hit.at);
  ok('a video: its page, then the moment', await pageShown() === 'Clips', hit);
  await page.waitForTimeout(400);   // (the view moves there for a moment)
  const edges = await page.evaluate((id) => ({
    right: moodboard.nodes.get(id).getBoundingClientRect().right, panel: moodboard.search.box.getBoundingClientRect().left,
  }), video.id);
  ok('shown beside the panel, not under it', edges.right <= edges.panel + 1, edges);
  await shot(page, '2-video');

  await page.focus('#search-input');
  await page.keyboard.press('Escape');
  ok('Esc in the field closes it', await page.evaluate(() => moodboard.search.box.hidden));
  await page.keyboard.press('Control+f');
  ok('Ctrl+F opens this search, not the browser’s', await isReadyToType());
  await page.keyboard.press('Escape');

  await api('POST', '/api/texts', { text: 'SLOW: an owl at night', x: 0, y: 600 });
  await page.waitForFunction(() => moodboard.$('#search-btn').classList.contains('indexing'), null, { timeout: 4000 });
  const buttonTitle = () => page.evaluate(() => moodboard.$('#search-btn').title);
  const title = await buttonTitle();
  ok('a ring while it gets ready', /Getting the board ready to search: 0 of 1/.test(title), title);
  await page.screenshot({ path: process.env.OUT + '/3-ring.png', clip: { x: 1100, y: 0, width: 200, height: 80 } });
  await page.waitForFunction(() => !moodboard.$('#search-btn').classList.contains('indexing'), null, { timeout: 8000 });
  ok('gone when it’s done', await buttonTitle() === 'Search (⌘F)');
  ok('no errors', !errors.length, errors);
});

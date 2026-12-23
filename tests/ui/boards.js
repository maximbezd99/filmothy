// Which board a page shows: by its address, each tab its own, and never because of what's done elsewhere.
const { BASE, api, boardUrl, errors, itemSelector, mcp, newPage, ok, openBoard, run, shot, upload, wait } = require('./browser');

const shown = (page) => page.evaluate(() => filmothy.board?.name ?? null);
const shows = (page, name) => page.waitForFunction((n) => (filmothy.board?.name ?? null) === n && document.querySelector('#home').hidden === !!n, name)
  .then(() => true, () => false);
const address = (page) => page.evaluate(() => location.hash.slice(1));
const id = {};   // of each board, by its name
const texts = (page) => page.evaluate(() => [...filmothy.all.values()].map((i) => i.text).sort().join());
const screen = () => mcp('get_user_screen');
const added = (board, text) => mcp('edit_board', { board, ops: [{ op: 'add_text', text }] });

async function checkAddresses(page) {
  ok('without one in the address: the boards', await shows(page, null));
  await page.click('.card >> text=Storm');
  ok('a board, from the list', await shows(page, 'Storm') && await address(page) === id.Storm);
  await page.click('#back-btn');
  await shows(page, null);
  await page.click('.card >> text=Harbour – été');
  ok('another, with its id in the address', await shows(page, 'Harbour – été') && await address(page) === id['Harbour – été']);
  await page.goBack();
  ok('back: the boards', await shows(page, null));
  await page.goBack();
  ok('back again: the first', await shows(page, 'Storm') && await texts(page) === 'in Storm');
  await page.goForward(); await page.goForward();
  ok('and forward', await shows(page, 'Harbour – été') && await texts(page) === 'in Harbour – été');
  await page.reload();
  ok('a reload stays on it', await shows(page, 'Harbour – été'));
  await openBoard(page, BASE);
  ok('the app’s bare address leads to the last one shown', await shows(page, 'Harbour – été'));
  await page.click('#back-btn'); await shows(page, null); await page.reload();
  ok('a reload of the list stays on the list', await shows(page, null));
  await page.evaluate(() => { location.hash = 'nowhere'; });
  await page.waitForFunction(() => /no board with the id/.test(document.querySelector('#toast').textContent));
  ok('one that isn’t there: said, and the list', await shows(page, null) && await address(page) === '', await page.textContent('#toast'));
}

async function checkTwoTabs(one, two) {
  await openBoard(one, boardUrl(id.Storm)); await openBoard(two, boardUrl(id['Harbour – été']));
  await Promise.all([added(id.Storm, 'S'), added(id['Harbour – été'], 'H')]);
  const came = (page, text) => page.waitForFunction((t) => [...filmothy.all.values()].some((i) => i.text === t), text);
  await Promise.all([came(one, 'S'), came(two, 'H')]);
  ok('two tabs, two boards: each gets its own changes', await texts(one) === 'S,in Storm' && await texts(two) === 'H,in Harbour – été');
  [, id.Third] = /^Board (\w+)/.exec(await mcp('create_board', { name: 'Third' }));
  await added(id.Third, 'far away'); await mcp('get_board', { board: id.Third });
  await wait(1000);
  ok('an assistant working elsewhere switches neither', await shown(one) === 'Storm' && await shown(two) === 'Harbour – été');
  await one.click('#add-text');
  await one.keyboard.type('typed here'); await one.keyboard.press('Escape');
  await one.waitForTimeout(800);
  const { items } = await api('GET', `/api/boards/${id.Storm}/items`);
  ok('what’s typed in a tab lands on its board', items.some((i) => i.text === 'typed here'), items.map((i) => i.text));
}

async function checkWhatIsSaid(page) {
  await openBoard(page, boardUrl(id.Storm));
  const pic = await upload('tall.png', { x: 0, y: 900, caption: 'The pier' });
  const at = await api('GET', `/api/boards/${id.Storm}/items/${pic.id}`);
  await page.waitForFunction((id) => filmothy.items.has(id), pic.id);
  await page.evaluate((id) => filmothy.focusItem(id), pic.id);
  await page.waitForSelector(itemSelector(pic.id) + '.selected');
  await page.waitForTimeout(1200);
  const said = await screen();
  const wanted = new RegExp(`Board ${id.Storm} "Storm", page "Default".*\nSelected: #${at.n} image.*"The pier"\nIn sight: `);
  ok('an assistant is told what’s selected and in sight', wanted.test(said), said);
  await page.keyboard.press('Escape');
  await page.click('#back-btn'); await shows(page, null); await page.waitForTimeout(1000);
  ok('and that it’s the list of boards', /The list of boards/.test(await screen()), await screen());
}

async function checkRenamedAndDeleted(page, other) {
  await openBoard(page, boardUrl(id.Storm));
  await mcp('rename_board', { board: id.Storm, new_name: 'Calm' });
  ok('renamed elsewhere: the page goes on with it', await shows(page, 'Calm') && await address(page) === id.Storm && await page.title() === 'Calm');
  await added(id.Storm, 'after');
  await page.waitForFunction(() => [...filmothy.all.values()].some((i) => i.text === 'after'));
  await page.evaluate(() => filmothy.deleteItem([...filmothy.all.values()].find((i) => i.text === 'after').id));
  await page.waitForTimeout(500);
  const { items } = await api('GET', `/api/boards/${id.Storm}/items`);
  ok('and changes it as before', !items.some((i) => i.text === 'after'));
  await openBoard(other, boardUrl(id.Third));
  await mcp('delete_board', { board: id.Storm });
  ok('deleted elsewhere: said, and the list', await shows(page, null) && /“Calm” was deleted/.test(await page.textContent('#toast')));
  ok('the other tab stays where it is', await shown(other) === 'Third');
  await mcp('create_board', { name: 'Fourth' });
  await page.waitForSelector('.card >> text=Fourth');
  ok('the list follows what’s made elsewhere', !(await page.$('.card >> text=Calm')));
}

run(async () => {
  for (const name of ['Harbour – été', 'Storm']) {
    ({ id: id[name] } = await api('POST', '/api/boards', { name }));
    await api('POST', '/texts', { text: 'in ' + name, x: 0, y: 0 });
  }
  const one = await newPage({ viewport: { width: 1200, height: 800 } }), two = await newPage({ viewport: { width: 1200, height: 800 } });
  await openBoard(one, BASE);
  await checkAddresses(one);
  await checkTwoTabs(one, two);
  await two.context().close();
  await checkWhatIsSaid(one);
  await shot(one, '01-list');
  await checkRenamedAndDeleted(one, await newPage({ viewport: { width: 900, height: 700 } }));
  ok('no errors', !errors.length, errors);
});

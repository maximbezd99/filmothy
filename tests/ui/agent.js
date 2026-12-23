// An assistant and the user on one board: what it changes shows at once, and it knows what the user means by "this".
const { api, edit, errors, itemSelector, mcp, newPage, ok, openBoard, run, setView, upload, wait } = require('./browser');

const number = (said) => +/#(\d+)/.exec(said)[1];

// What get_board says of the user, once it says `what` (3 s at most).
async function told(what) {
  let said = '';
  for (let i = 0; i < 30 && !what.test(said); i++) {
    await wait(100);
    said = (await mcp('get_board')).split('\n').filter((l) => /^The user/.test(l)).join('\n');
  }
  return [what.test(said), said];
}

run(async () => {
  await api('POST', '/api/boards', { name: 'agent' });
  const picture = await upload('tall.png', { page: 'Default' });
  await edit({ op: 'add_page', page: 'Notes' });
  const page = await newPage({ viewport: { width: 1200, height: 800 } }, 7000);
  await openBoard(page);
  await page.waitForSelector(itemSelector(picture.id));
  await setView(page, { s: .5, x: 100, y: 120 });
  ok('told where the user looks', ...await told(/on the page Default.*sees -200,-240 2400×/));

  await page.evaluate((id) => filmothy.select(id), picture.id);
  ok('told what’s selected', ...await told(new RegExp(`#${picture.n}\\b`)));
  ok('its toolbar has its number', await page.textContent(itemSelector(picture.id) + ' .number') === '#' + picture.n);

  const said = await edit({ op: 'add_text', texts: ['first', 'second'], to: { right_of: picture.n } }, { op: 'update', items: '@1', add_tags: ['Mine'] });
  await page.waitForFunction(() => [...filmothy.items.values()].filter((i) => i.tags?.length).length === 2);
  ok('a list of edits shows at once', await page.evaluate((n) => [...filmothy.items.values()].some((i) => i.n === n && i.text === 'first'), number(said)));
  await edit({ op: 'undo', rev: +/"rev":(\d+)/.exec(said)[1] });
  await page.waitForFunction(() => filmothy.items.size === 1);
  ok('and is gone when it’s undone', true);

  await page.evaluate(() => filmothy.showPage(filmothy.board.pages[1].id));
  ok('told of another page', ...await told(/on the page Notes/));
  ok('no errors in the page', !errors.length, errors.join('; '));
});

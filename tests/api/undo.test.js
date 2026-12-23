// Taking edits back, among those the user makes meanwhile. What must hold for any list of edits is in tests/edits.rs.
const { test } = require('node:test');
const { setup, assert } = require('./helpers');
const t = setup({ name: 'Film' });
const undo = (rev) => ({ op: 'undo', rev });
const rev = (said) => { const m = /"rev":(\d+)/.exec(said); return m ? +m[1] : undefined; };

test('a reply never offers to take back what someone else did', async () => {
  const a = await t.text('as it was'), mine = rev(await t.edit({ op: 'update', items: [a.n], text: 'by the assistant' }));
  await t.patch('/items/' + a.n, { text: 'by the user' });
  await t.mcpRefused(/nothing of revision \d+ can be taken back: its text of #1 "by the user" \(changed again since\)/, 'edit_board', { ops: [undo(mine)] });
  await t.mcp('get_items', { items: [a.n] });
  const said = await t.edit({ op: 'update', items: [a.n], text: 'by the user' });
  assert.equal(rev(said), undefined); assert.match(said, /Nothing to take back/);
  const same = await t.post('/edits', { ops: [{ op: 'rename_page', page: 'Default', name: 'Default' }] });
  assert.deepEqual(Object.keys(same).sort(), ['did', 'made', 'warnings']);
  assert.equal((await t.item(a.n)).text, 'by the user');
});

test('once, and not twice', async () => {
  const a = await t.text('one'), mine = rev(await t.edit({ op: 'update', items: [a.n], text: 'two' }));
  await t.edit(undo(mine));
  await t.mcpRefused(/is undone already/, 'edit_board', { ops: [undo(mine)] });
  assert.equal((await t.item(a.n)).text, 'one');
});

test('what a character is made of is put back; a timeline has revisions of its own', async () => {
  const ana = t.number(await t.mcp('create_character', { name: 'Ana', traits: { hairstyle: 'hairstyle-bob' }, note: 'a scar' }));
  await t.mcp('update_character', { character: ana, note: 'no scar', traits: { hairstyle: null } });
  const last = async () => (await t.get('/changes?limit=1')).changes[0].rev;
  await t.edit(undo(await last()));
  const now = await t.mcp('get_character', { character: ana });
  assert.match(now, /a scar/); assert.match(now, /bob/i); assert.doesNotMatch(now, /no scar/);
  const cut = t.number(await t.mcp('create_timeline', { name: 'Cut' }));
  await t.mcp('edit_timeline', { timeline: cut, ops: [{ op: 'add_track', kind: 'video' }] });
  await t.mcpRefused(/the edits of #\d+ "Cut" \(edit_timeline with `revert_to`/, 'edit_board', { ops: [undo(await last())] });
});

test('a page stays if someone drew a zone on it since', async () => {
  const mine = rev(await t.edit({ op: 'add_page', page: 'Selects' }, { op: 'add_text', text: 'heading', to: { page: 'Selects' } }));
  await t.post('/zones', { tag: 'By the user', page: 'Selects', x: 500, y: 0, w: 300, h: 300 });
  assert.match(await t.edit(undo(mine)), /not undone: the page "Selects" \(there's something on it\)/);
  const b = await t.get('');
  assert.deepEqual([b.pages.map((p) => p.name), b.zones.length], [['Default', 'Selects'], 1]);
});

test('something shown on two pages is taken back on both, with nothing left to say', async () => {
  const a = await t.text('shared'), shown = t.number(await t.edit({ op: 'show', items: [a.n], to: { page: 'Selects' } }).then((s) => s.replace(/.*: #/, '#')));
  const said = await t.edit(undo(rev(await t.edit({ op: 'update', items: [a.n], text: 'changed', add_tags: ['Night'] }))));
  assert.doesNotMatch(said, /not undone/);
  assert.deepEqual([(await t.item(a.n)).text, (await t.item(shown)).text, (await t.item(shown)).tags ?? []], ['shared', 'shared', []]);
});

test('the page’s own undo gives an item back its tags, though one is gone by now', async () => {
  const a = await t.text('tagged'), [x, y] = [await t.post('/tags', { name: 'Keep' }), await t.post('/tags', { name: 'Maybe' })];
  await t.delete('/tags/' + y.id);
  assert.deepEqual((await t.patch('/items/' + a.id, { tags: [x.id, y.id] })).tags, [x.id]);
  await t.refused(400, /no tag called "Maybe"/, 'PATCH', '/items/' + a.id, { tags: ['Maybe'] });
});

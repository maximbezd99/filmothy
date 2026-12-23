// Lists of edits, as assistants make them (`edit_board`) and scripts (`POST /edits`): the same edits.
// What must hold for any of them is in tests/edits.rs.
const { test } = require('node:test');
const { setup, png, assert } = require('./helpers');
const t = setup({ name: 'Film' });
const revision = (said) => +/"rev":(\d+)/.exec(said)[1];
const over = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
const on = async (query) => (await t.get('/items?limit=1000&' + query)).items;
const notes = {};

test('add many at once, and go on with what was made', async () => {
  const said = await t.edit(
    { op: 'add_page', page: 'Shots' },
    { op: 'add_text', texts: ['one', 'two', 'three', 'four', 'five'], columns: 2, to: { page: 'Shots', x: 0, y: 0 }, tags: ['Draft'] },
    { op: 'update', items: '@2', font_size: 40 },
    { op: 'add_text', text: 'after them', to: { below: '@2' } },
  );
  assert.match(said, /^1\. .*Shots.*\n2\. added 5 texts on Shots: #1 #2 #3 #4 #5 in rows of 2 .*\n3\. .*\n4\. added 1 text on Shots: #6 at 0,/s);
  const all = await on('page=Shots');
  assert.deepEqual(all.slice(0, 5).map((i) => [i.text, i.font]), ['one', 'two', 'three', 'four', 'five'].map((x) => [x, 40]));
  assert.ok(all[0].y === all[1].y && all[2].y > all[0].y && all[5].y > all[4].y);
  assert.equal((await t.get('/items?tag=draft')).total, 5);
  notes.all = all;
});

test('all or none, and what was wrong with which', async () => {
  const rev = (await t.get('/changes')).rev, bad = async (about, ...ops) => {
    await t.mcpRefused(about, 'edit_board', { ops });
    await t.call('POST', '/edits', { ops }).then((r) => { assert.ok(r.status === 400 || r.status === 404, r.status); assert.match(r.body.error, about); });
  };
  const fine = { op: 'update', items: [1], text: 'changed' };
  await bad(/edit 2 \(update\): there's no item #99 .*Nothing was changed/, fine, { op: 'update', items: [99], caption: 'x' });
  await bad(/edit 2: there's no op `fly` \(there are add_text, /, fine, { op: 'fly' });
  await bad(/edit 1 \(update\) can't be read: unknown field `colour`/, { op: 'update', items: [1], colour: 'red' });
  await bad(/edit 1 \(update\).*no page called "Nope"/, { op: 'update', items: { page: 'Nope' }, caption: 'x' });
  await bad(/`items` says nothing about which/, { op: 'update', items: {}, caption: 'x' });
  await bad(/edit 1 \(update\): no item matches/, { op: 'update', items: { text: 'nowhere' }, caption: 'x' });
  await bad(/"@3" is what an earlier edit/, fine, { op: 'move', items: '@3', by: [1, 1] });
  await bad(/what edit 1 made is deleted by now/, { op: 'add_text', text: 'x' }, { op: 'delete', items: '@1' }, { op: 'move', items: '@1', by: [1, 1] });
  await bad(/at least one/);
  assert.equal((await t.item(1)).text, 'one');
  assert.equal((await t.get('/changes')).rev, rev);
});

test('deleting by what they are needs their number; back from the trash, or undone', async () => {
  await t.mcpRefused(/this would delete 5 texts on Shots.*`expect`: 5/, 'edit_board', { ops: [{ op: 'delete', items: { tag: 'Draft' } }] });
  await t.mcpRefused(/it's 5 now, not 4/, 'edit_board', { ops: [{ op: 'delete', items: { tag: 'Draft' }, expect: 4 }] });
  const said = await t.edit({ op: 'delete', items: { tag: 'Draft' }, expect: 5 });
  assert.deepEqual((await on('page=Shots')).map((i) => i.n), [6]);
  assert.match(await t.mcp('get_items', { trash: true, text: 'two' }), /^1 in the trash.*\n#2 text from Shots "two" deleted in the last hour/);
  assert.match(await t.edit({ op: 'restore', items: [2, 3] }), /#2.*#3/);
  assert.match(await t.edit({ op: 'undo', rev: revision(said) }), /3 things put back/);
  const strip = (l) => l.map(({ n, x, y, text, tags }) => [n, x, y, text, tags]);
  assert.deepEqual(strip(await on('page=Shots')), strip(notes.all));
});

test('what’s in the trash is found by the same filters as what’s on the board', async () => {
  await t.edit({ op: 'add_page', page: 'Bin' }, { op: 'add_zone', tag: 'Corner', page: 'Bin', x: 4900, y: -50, width: 500, height: 500 },
    { op: 'add_text', text: 'Scene 5', font_size: 80, to: { page: 'Bin', x: 0, y: 0 } }, { op: 'add_text', text: 'alpha', to: { page: 'Bin', x: 0, y: 200 } },
    { op: 'add_text', text: 'beta', tags: ['Draft'], to: { page: 'Bin', x: 5000, y: 0 } },
    { op: 'add_text', text: 'Scene 6', font_size: 80, to: { page: 'Bin', x: 0, y: 600 } },
    { op: 'add_text', text: 'delta', to: { page: 'Bin', x: 0, y: 800 } });
  await t.edit({ op: 'delete', items: { page: 'Bin', pattern: 'alpha|beta|delta' }, expect: 3 });
  const found = async (q) => [...(await t.mcp('get_items', { trash: true, page: 'Bin', ...q })).matchAll(/^#.*"(\w+)"/gm)].map((m) => m[1]).join();
  assert.deepEqual([await found({ within: [4900, -100, 900, 900] }), await found({ untagged: true }),
    await found({ under: 'Scene 6' }), await found({ tag: 'Corner' })],
    ['beta', 'delta,alpha', 'delta', 'beta']);
  await t.mcpRefused(/`items` says nothing about which/, 'edit_board', { ops: [{ op: 'restore', items: {} }] });
  assert.match(await t.edit({ op: 'restore', items: { page: 'Bin', untagged: true } }), /put back 2 texts on Bin/);
  const n = (await on('page=Bin&text=alpha'))[0].n;
  await t.edit({ op: 'update', items: [n], text: 'gamma' }, { op: 'delete', items: [n] });
  assert.equal(await found({ text: 'gamma' }), 'gamma', 'as it was last, not when it was first deleted');
  await t.edit({ op: 'delete_page', page: 'Bin' }, { op: 'delete_tag', tag: 'Corner' });
});

test('undo leaves alone what was changed since, and says so', async () => {
  await t.mcpRefused(/one text for 2 texts/, 'edit_board', { ops: [{ op: 'update', items: [1, 2], text: 'mine' }] });
  const said = await t.edit(...[1, 2].map((n) => ({ op: 'update', items: [n], text: 'mine' })));
  await t.patch('/items/2', { text: 'by the user' });
  assert.match(await t.edit({ op: 'undo', rev: revision(said) }), /its text of #2 .*changed again since/);
  assert.deepEqual([(await t.item(1)).text, (await t.item(2)).text], ['one', 'by the user']);
  await t.mcpRefused(/nothing is known of revision 5/, 'edit_board', { ops: [{ op: 'undo', rev: 5 }] });
});

test('laid out: in the order asked for, in a zone, apart from all else', async () => {
  for (let n = 12; n > 0; n--) await t.upload(png(40, 30, n), `name=p${n}.png&caption=Prop ${n}&page=Shots&x=${3000 + n}&y=${3000 - n}`);
  await t.edit({ op: 'add_zone', tag: 'Mess', page: 'Shots', x: 2950, y: 2950, width: 1400, height: 1500 },
    { op: 'arrange', items: { page: 'Shots', text: 'Prop' }, to: { page: 'Shots', zone: 'Mess' }, sort: 'name', columns: 4 });
  const laid = await on('page=Shots&tag=Mess&kind=image');
  assert.deepEqual(laid.map((i) => i.caption), Array.from({ length: 12 }, (_, n) => `Prop ${n + 1}`), 'Prop 2 before Prop 10');
  assert.ok(laid.every((a) => laid.every((b) => a.id === b.id || !over({ ...a, h: a.w * 0.75 }, { ...b, h: b.w * 0.75 }))));
  await t.mcpRefused(/no free spot of 900×\d+ px in the zone "Mess" \(1400×1500\): make the zone larger/, 'edit_board',
    { ops: [{ op: 'arrange', items: { tag: 'Mess' }, to: { zone: 'Mess' }, width: 900 }] });
  assert.match(await t.edit({ op: 'move', items: [laid[0].n], to: { page: 'Shots', x: laid[1].x, y: laid[1].y } }),
    new RegExp(`Look: .*#${laid[0].n}.*#${laid[1].n}`));
});

test('patterns look around too; a wrong one is refused with why, one that would take for ever at once', async () => {
  await t.edit({ op: 'add_page', page: 'Around' });
  await t.edit({ op: 'add_text', texts: ['S7 take 1', 'S07 take 2', 'S70 take 3', `S7 ${'a'.repeat(4000)}`], to: { page: 'Around' } });
  const said = async (pattern) => (await t.get(`/items?page=Around&pattern=${encodeURIComponent(pattern)}`)).items.map((i) => i.text.slice(0, 10));
  assert.deepEqual(await said('^s0?7(?!\\d) take'), ['S7 take 1', 'S07 take 2']);
  assert.deepEqual(await said('(?<=take )[23]$'), ['S07 take 2', 'S70 take 3']);
  const swap = (pattern, with_) => ({ ops: [{ op: 'replace_text', items: { page: 'Around', text: 'take' }, pattern, with: with_ }] });
  assert.match(await t.mcp('edit_board', swap('S(0?)7(?!\\d)', 'Scene ${1}7')), /replaced 2 times/);
  assert.deepEqual(await said('^Scene'), ['Scene 7 ta', 'Scene 07 t']);
  await t.mcpRefused(/the pattern `S\(7` isn't a regular expression that can be used: .*parenthesis/, 'edit_board', swap('S(7', 'x'));
  await t.refused(400, /`\[a` isn't a regular expression that can be used/, 'GET', '/items?pattern=[a');
  const from = Date.now();
  await t.refused(400, /takes too long to look for/, 'GET', `/items?page=Around&pattern=${encodeURIComponent('(?:a(?!b)|aa(?!b))+!')}`);
  assert.ok(Date.now() - from < 1500, `${Date.now() - from} ms`);
  await t.edit({ op: 'delete_page', page: 'Around' });
});

test('text: a part of it, with a pattern, nothing else', async () => {
  const n = t.number(await t.edit({ op: 'add_text', text: 'The horse and the horses.\n\nHorse!', to: { page: 'Shots' } }));
  assert.match(await t.edit({ op: 'replace_text', items: [n], find: 'horse', with: 'mule' }), /replaced 2 times in 1 text/);
  await t.edit({ op: 'replace_text', items: [n], pattern: '(?i)(h)orse', with: '${1}arp' });
  assert.equal((await t.item(n)).text, 'The mule and the mules.\n\nHarp!');
  const m = t.number(await t.edit({ op: 'add_text', text: 'S07 take 1, 40px for $5', to: { page: 'Shots' } }));
  await t.edit({ op: 'replace_text', items: [m], pattern: 'S(\\d+) take (\\d), (?<w>\\d+)px', with: 'Scene $1b_$2_ok, $wpt $$1'.replace('$wpt', '${w}pt') });
  assert.equal((await t.item(m)).text, 'Scene 07b_1_ok, 40pt $1 for $5');
  await t.mcpRefused(/`with` says \$2, and the pattern has the groups \$1: write \$\$/, 'edit_board',
    { ops: [{ op: 'replace_text', items: [m], pattern: '(\\d+)pt', with: '$2px' }] });
  await t.mcpRefused(/"horse" isn't in it/, 'edit_board', { ops: [{ op: 'replace_text', items: [n], find: 'horse', with: 'x' }] });
});

test('pages, tags and zones', async () => {
  await t.edit({ op: 'add_tag', tag: 'Night', color: 'blue' }, { op: 'update', items: [1], add_tags: ['Night'] },
    { op: 'update', items: [2, 3], add_tags: ['night shoot'] });
  assert.match(await t.edit({ op: 'merge_tag', tag: 'night shoot', into: 'Night' }), /2 items .*3 items have Night now/);
  assert.deepEqual((await on('tag=Night')).map((i) => i.n), [1, 2, 3]);
  assert.ok(!(await t.get('')).tags.some((x) => x.name === 'night shoot'));
  const shown = await t.edit({ op: 'add_page', page: 'Selects' }, { op: 'show', items: [3, 1], to: { page: 'Selects' }, columns: 5 });
  assert.match(shown, /#\d+ \(of #3\) #\d+ \(of #1\)/);
  assert.deepEqual((await on('page=Selects')).map((i) => i.text), ['three', 'one']);
  await t.edit({ op: 'rename_page', page: 'Selects', name: 'Picks' }, { op: 'update_zone', zone: 'Mess', x: 5000, move_items: true });
  assert.ok((await on('tag=Mess')).every((i) => i.x >= 5000));
  await t.edit({ op: 'delete_zone', zone: 'Mess' }, { op: 'delete_page', page: 'Picks' }, { op: 'delete_tag', tag: 'Mess' });
  const b = await t.get('');
  assert.deepEqual([b.pages.map((p) => p.name), b.zones, (await t.item(1)).text], [['Default', 'Shots'], [], 'one']);
});

test('a change of someone else isn’t written over unseen', async () => {
  const me = await t.assistant();
  await t.mcp('get_items', { items: [1] }, me);
  await t.patch('/items/1', { text: 'typed by the user' });
  const r = await t.tool('edit_board', { ops: [{ op: 'update', items: [1], text: 'over it' }] }, me);
  const said = r.content.map((c) => c.text).join('\n');
  assert.match(said, /user/); assert.match(said, /typed by the user|changed/);
});

test('the newest first, on any page', async () => {
  const added = async (text, page) => t.number(await t.edit({ op: 'add_text', text, to: { page } }));
  const [a, b] = [await added('older', 'Default'), await added('newer', 'Shots')];
  assert.match(await t.mcp('get_items', { newest: true }), new RegExp(`\\n#${b} text on Shots .*"newer"\\n#${a} text on Default .*"older"\\n`));
  assert.deepEqual((await t.get('/items?newest=true&limit=2')).items.map((i) => i.n), [b, a]);
});

test('a name above each of several items, as wide as it and in their order', async () => {
  await t.edit({ op: 'add_page', page: 'Named' }, { op: 'add_text', texts: ['a', 'b', 'c'], width: 200, to: { page: 'Named', gap: 60 }, columns: 2 },
    { op: 'add_text', texts: ['Name A', 'Name B', 'Name C'], above: '@2', font_size: 20, tags: ['Names'] });
  const on = (await t.get('/items?page=Named')).items, at = (text) => on.find((i) => i.text === text);
  for (const n of ['a', 'b', 'c']) {
    const [name, item] = [at(`Name ${n.toUpperCase()}`), at(n)];
    assert.deepEqual([name.x, name.w, name.font], [item.x, item.w, 20]);
    assert.ok(name.y < item.y - 20 && name.y > item.y - 50, `${name.y} is over ${item.y}`);
  }
  assert.doesNotMatch(await t.mcp('get_items', { page: 'Named' }), /lie on/);
  await t.mcpRefused(/needs a text for each: there are 1 for 3 texts on Named/, 'edit_board',
    { ops: [{ op: 'add_text', text: 'one', above: { page: 'Named', pattern: '^[abc]$' } }] });
  await t.mcpRefused(/`above` says where they go already/, 'edit_board', { ops: [{ op: 'add_text', text: 'one', above: [on[0].n], to: { x: 0, y: 0 } }] });
});

test('how large a text is once it was changed, and when things were added', async () => {
  const { n } = (await t.get('/items?page=Named')).items[0];
  assert.match(await t.edit({ op: 'update', items: [n], text: 'one line\nand another' }), new RegExp(`#${n}, now 200×~\\d+\n`));
  assert.match(await t.edit({ op: 'replace_text', items: [n], find: 'another', with: 'more' }), /now 200×~\d+\n/);
  assert.match(await t.mcp('get_items', { items: [n] }), /\nadded in the last hour\n/);
  assert.match(await t.mcp('get_items', { newest: true }), /\nAdded in the last hour:\n#/);
  assert.match(await t.mcp('get_board'), /\nLast added to: Named \(in the last hour\), /);
});

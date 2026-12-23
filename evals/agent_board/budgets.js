// What every tool answers, how long that is and how long it takes, on boards of different sizes, without an assistant:
//   node evals/agent_board/budgets.js S,XL [--json <file>] [--bin <a build to measure>]
// `cargo test --test agent_board` runs it for S and XL; X100 is a hundred times a real board (about a minute).
const fs = require('fs'), os = require('os'), path = require('path');

const [sizes = 'S,XL', ...rest] = process.argv.slice(2), after = (k) => rest[rest.indexOf(k) + 1];
if (rest.includes('--bin')) process.env.FILMOTHY_BIN = path.resolve(after('--bin'));
const board = require('../../tests/lib/board'), openrouter = require('../../tests/lib/openrouter'), world = require('./world');

// In characters. An assistant reads the first two before anything else, and Claude Code cuts a reply at 25,000 tokens (about 60,000).
const MAX = { tools: 30_000, instructions: 2_000, reply: 14_000, whole: 42_000, edit: 2_500 };
const MAX_MS = 1500;

const texts = (n) => Array.from({ length: n }, (_, i) => `note ${i + 1}`);
const last = (said) => +/"rev":(\d+)/.exec(said)[1];

// [name, arguments (or a function of the last reply), the most characters]
const READS = [
  ['get_board', {}, MAX.reply], ['get_board', { find: 'epi' }, MAX.reply], ['get_items', {}, MAX.reply],
  ['get_items', { page: 'Takes' }, MAX.reply], ['get_items', { page: 'Takes', from: 1 }, MAX.reply],
  ['get_items', { page: 'Takes', under: 'Scene 7 — the ford' }, MAX.reply],
  ['get_items', { page: 'Takes', pattern: '^S07' }, MAX.reply], ['get_items', { page: 'Locations' }, MAX.reply],
  ['get_items', { page: 'Script', full: true }, MAX.whole],
  ['get_items', { newest: true }, MAX.reply], ['get_items', { text: 'overtime' }, MAX.reply], ['get_items', { items: [1, 2, 3] }, MAX.reply],
  ['get_items', { trash: true }, MAX.reply], ['search', { query: 'the wrangler per day' }, MAX.reply], ['search', { query: 'KX-4471' }, MAX.reply],
  ['view_images', { page: 'Characters' }, MAX.reply], ['view_page', { page: 'Locations' }, MAX.reply], ['list_models', { kind: 'image' }, MAX.reply],
  ['list_generations', {}, MAX.reply], ['get_timeline', {}, MAX.reply], ['search_assets', {}, MAX.reply],
  ['list_boards', {}, MAX.reply], ['get_user_screen', {}, MAX.reply],
];
const EDITS = [
  ['one text', [{ op: 'add_text', text: 'hello', to: { page: 'Notes' } }]],
  ['a hundred texts', [{ op: 'add_page', page: 'Many' }, { op: 'add_text', texts: texts(100), columns: 10, to: { page: 'Many' } }]],
  ['lay out what a filter finds', [{ op: 'arrange', items: { page: 'Locations', text: 'Prop' }, to: { page: 'Locations', zone: 'Mess' }, sort: 'name' }]],
  ['tag what a filter finds', [{ op: 'update', items: { page: 'Takes', pattern: '^S07' }, add_tags: ['Ford'] }]],
];
const REST = (on) => [['GET', '/api'], ['GET', '/api/screens'], ['GET', '/openapi.json'],
  ['GET', `${on}/items?page=Takes&limit=50`], ['GET', `${on}/changes?limit=20`], ['GET', on]];

async function connect(base, film) {
  let session, id = 0;
  const rpc = async (method, params) => {
    const r = await fetch(base + '/mcp', {
      method: 'POST', headers: { 'content-type': 'application/json', ...(session && { 'mcp-session-id': session }) },
      body: JSON.stringify({ jsonrpc: '2.0', id: ++id, method, params }),
    });
    session ||= r.headers.get('mcp-session-id');
    return r.json();
  };
  const hello = await rpc('initialize', { protocolVersion: '2025-06-18' });
  const { tools } = (await rpc('tools/list')).result, needsBoard = new Set(tools.filter((t) => t.inputSchema.required?.includes('board')).map((t) => t.name));
  const tool = async (name, args) => {
    const at = performance.now(), { result, error } = await rpc('tools/call', { name, arguments: { ...(needsBoard.has(name) && { board: film }), ...args } });
    const said = error ? error.message : result.content.map((c) => c.text || '').join('\n');
    return { said, failed: !!(error || result.isError), chars: said.length, ms: Math.round(performance.now() - at) };
  };
  return { tools, tool, instructions: hello.result.instructions };
}

async function measure(size, row, wrong) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'filmothy-budgets-')), library = path.join(dir, 'library');
  const shows = world.make(library, 'Film', size), router = await openrouter.start();
  for (const [bytes, words] of shows) router.pictures.set(bytes, words);
  const s = await board.serve({ library, config: path.join(dir, 'config'), openrouter: router.base, key: openrouter.KEY });
  try {
    const [{ id: film }] = await (await fetch(s.base + '/api/boards')).json(), on = '/api/boards/' + film;
    await world.searchable(async (method, url, body) => (await fetch(s.base + on + url,
      { method, headers: { 'content-type': 'application/json' }, body: body && JSON.stringify(body) })).json());
    const { tools, tool, instructions } = await connect(s.base, film);
    const read = tools.reduce((n, t) => n + JSON.stringify([t.name, t.description, t.inputSchema]).length, 0);
    row(size, 'what’s read before the first call', `${tools.length} tools`, { chars: read + instructions.length, ms: 0 }, MAX.tools + MAX.instructions);
    for (const [name, args, most] of READS) row(size, name, JSON.stringify(args), await tool(name, args), most);
    for (const [what, ops] of EDITS) {
      const done = await tool('edit_board', { ops });
      row(size, 'edit_board', what, done, MAX.edit);
      row(size, 'edit_board', `undo: ${what}`, await tool('edit_board', { ops: [{ op: 'undo', rev: last(done.said) }] }), MAX.edit);
    }
    for (const [method, url] of REST(on)) {
      const at = performance.now(), chars = (await (await fetch(s.base + url, { method })).text()).length;
      row(size, `${method} ${url.replace(film, '{board}')}`, '', { chars, ms: Math.round(performance.now() - at) }, [on, '/openapi.json'].includes(url) ? undefined : 60_000);
    }
    for (const t of tools) {
      const r = await tool(t.name, { nonsense: 1 });
      if (!r.failed || !/nonsense/.test(r.said)) wrong.push(`${t.name} takes an argument it doesn’t know: ${r.said.slice(0, 120)}`);
    }
  } finally {
    await s.stop();
    router.close();
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

(async () => {
  const rows = [], wrong = [];
  const row = (size, name, what, r, most) => {
    rows.push({ size, name, what, chars: r.chars, ms: r.ms, most });
    if (r.failed) wrong.push(`${size}: ${name} ${what} was refused: ${r.said.slice(0, 200)}`);
    if (most && r.chars > most) wrong.push(`${size}: ${name} ${what} answers with ${r.chars} characters, over ${most}`);
    if (most && r.ms > MAX_MS) wrong.push(`${size}: ${name} ${what} took ${r.ms} ms, over ${MAX_MS}`);
  };
  for (const size of sizes.split(',')) await measure(size, row, wrong);
  if (rest.includes('--json')) fs.writeFileSync(after('--json'), JSON.stringify(rows));
  const names = [...new Set(rows.map((r) => `${r.name} ${r.what}`))], all = sizes.split(',');
  console.log(`${'characters (ms)'.padEnd(72)}${all.map((s) => s.padStart(18)).join('')}`);
  for (const n of names) {
    const cells = all.map((s) => rows.find((r) => r.size === s && `${r.name} ${r.what}` === n)).map((r) => `${r.chars} (${r.ms})`.padStart(18));
    console.log(n.slice(0, 70).padEnd(72) + cells.join(''));
  }
  for (const w of wrong) console.log(`WRONG ${w}`);
  process.exit(wrong.length ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });

// Real assistants (Claude Code, without its other tools) do everyday jobs on boards of different sizes over MCP:
//   node evals/agent_board/run.js --sizes S,L --models sonnet --trials 3 --out /tmp/agent-board
//   more: --tasks "tag many,count"  --bin <a build to measure>  --label <its name>  --parallel 8
//         --tools on-demand   as Claude Code does it: an assistant looks a tool up before it first uses it, instead of having read all of them
//         --via api   no MCP: only the address of the REST API's description, and a shell
//         --tasks "a long sitting"   one conversation of 24 requests (about $2); only when it's asked for by name
// It uses the Claude account that's signed in, so it costs: about $0.10 a job. Left out of `cargo test`.
// Every job is a line in <out>/<label>.jsonl; `node evals/agent_board/report.js <out>` adds them up.
const { spawn, execFile } = require('child_process'), fs = require('fs'), os = require('os'), path = require('path'), readline = require('readline');

const args = Object.fromEntries(process.argv.slice(2).join(' ').split(/\s*--/).filter(Boolean).map((a) => [a.split(' ')[0], a.split(' ').slice(1).join(' ')]));
if (args.bin) process.env.FILMOTHY_BIN = path.resolve(args.bin);
const API = args.via === 'api', TOOLS = API ? 'Read,Bash' : args.tools === 'on-demand' ? 'Read,ToolSearch' : 'Read';
const SHELL = ['curl', 'python3', 'head', 'tail', 'grep', 'cat', 'echo', 'wc', 'sort'].map((c) => `Bash(${c}:*)`).join(',');
const board = require('../../tests/lib/board'), openrouter = require('../../tests/lib/openrouter');
const world = require('./world'), { tasks } = require('./tasks'), { long } = require('./tasks_long');

const list = (v, all) => (v ? v.split(',') : all);
const LIMIT_MS = 15 * 60_000, LIMIT_USD = 3;
const about = (w) => (API ? `You work on a board in the app Filmothy, over its REST API at ${w.base} (described at ${w.base}/openapi.json).\n\n` : '');

/// The board Film with names in place of the ids of its pages and tags; the items of the `others`, as they are.
async function look(w) {
  const b = await w.api('GET', '');
  const page = (id) => b.pages.find((p) => p.id === id)?.name, tag = (id) => b.tags.find((t) => t.id === id)?.name;
  const items = b.items.map((i) => ({ ...i, caption: i.caption || '', page: page(i.page), tags: (i.tags || []).map(tag).sort(), priority: i.priority
    || 'default' }));
  for (const i of items.filter((x) => x.generated)) {
    i.refs = (await w.api('GET', `/items/${i.id}`)).generation?.references?.map((r) => r.item);
  }
  const others = {};
  for (const { id, name } of await w.api('GET', '/api/boards')) if (id !== w.film) others[name] = (await w.api('GET', '', undefined, id)).items;
  return { others, items, tags: b.tags, zones: b.zones.map((z) => ({ ...z, page: page(z.page), tag: tag(z.tag) })), pages: b.pages };
}

async function serve(dir, pictured) {
  const router = await openrouter.start({ shapes: true }), library = path.join(dir, 'library');
  for (const [bytes, words] of pictured) router.pictures.set(bytes, words);
  const server = await board.serve({ library, config: path.join(dir, 'config'), openrouter: router.base, key: openrouter.KEY });
  const api = async (method, url, body, on = w.film) => {
    const at = url.startsWith('/api/') ? url : `/api/boards/${on}${url}`;
    const r = await fetch(server.base + at, { method, headers: { 'content-type': 'application/json' }, body: body && JSON.stringify(body) });
    return r.json().catch(() => null);
  };
  const w = { dir, base: server.base, api }, id = async (name) => (await api('GET', '/api/boards')).find((b) => b.name === name)?.id;
  let page;
  /// The user has a page of the app open that shows this. It asks for news all the time, as the app's does.
  w.shows = async (screen) => {
    const ask = () => api('POST', '/api/sync?tab=user', { focused: true, ...screen });
    clearInterval(page);
    page = setInterval(() => ask().catch(() => {}), 2000);
    await ask();
  };
  w.stop = async () => { clearInterval(page); await server.stop(); router.close(); };
  w.film = await id('Film');
  return w;
}

const folder = () => fs.mkdtempSync(path.join(os.tmpdir(), 'filmothy-agent-')), erase = (dir) => fs.promises.rm(dir, { recursive: true, force: true });
/// Boards by size, made and read for searching once: every job has a copy.
const originals = new Map();
async function original(size) {
  const dir = folder(), shows = world.make(path.join(dir, 'library'), 'Film', size), s = await serve(dir, shows);
  await world.searchable(s.api);
  await s.stop();
  return { dir, shows };
}

async function prepare(size) {
  if (!originals.has(size)) originals.set(size, original(size));
  const { dir: from, shows } = await originals.get(size), dir = folder();
  const parts = fs.readdirSync(from).filter((f) => f !== 'config').map((f) => path.join(from, f));
  await new Promise((done, bad) => execFile('cp', ['-a', ...parts, dir], (e) => (e ? bad(e) : done())));
  const w = await serve(dir, shows);
  w.end = async () => { await w.stop(); await erase(dir); };
  await world.searchable(w.api);
  w.was = await look(w);
  w.pageIds = Object.fromEntries(w.was.pages.map((p) => [p.name, p.id]));
  w.isNew = (i) => !w.was.items.some((o) => o.id === i.id);
  return w;
}

/// -> { said, calls: [{ name, args, error, chars, images }], and what it took }
function assistant(w, task, model) {
  const cwd = path.join(w.dir, 'cwd'), config = path.join(w.dir, 'mcp.json');
  fs.mkdirSync(cwd);
  fs.writeFileSync(config, JSON.stringify({ mcpServers: API ? {} : { filmothy: { type: 'http', url: `${w.base}/mcp` } } }));
  const p = spawn('claude', ['-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose', '--model', model,
    '--mcp-config', config, '--strict-mcp-config', '--setting-sources', '', '--tools', TOOLS, '--allowedTools', API ? SHELL : 'mcp__filmothy',
    '--no-session-persistence', '--disable-slash-commands', '--max-budget-usd', String(task.usd || LIMIT_USD)], { cwd, stdio: ['pipe', 'pipe', 'pipe'] });
  const say = (content) => p.stdin.write(JSON.stringify({ type: 'user', message: { role: 'user', content } }) + '\n');
  const out = { said: '', calls: [], tokens_in: 0, tokens_out: 0, context: 0, usd: 0, turns: 0, checks: [] };
  const open = new Map(), seen = new Set(), started = Date.now();
  const turns = task.turns || [{ ask: task.ask }, ...(task.then ? [{ ask: task.then, before: task.meanwhile }] : [])];
  let errors = '', turn = 0;
  p.stderr.on('data', (d) => { errors += d; });
  const late = setTimeout(() => { out.failed = 'took too long'; p.kill('SIGKILL'); }, task.ms || LIMIT_MS);
  const hear = async (m) => {
    if (m.type === 'system' && m.subtype === 'init') out.tools = m.tools.length;
    if (m.type === 'assistant') {
      for (const c of m.message.content) {
        if (c.type !== 'tool_use') continue;
        const call = { name: c.name.replace('mcp__filmothy__', ''), args: JSON.stringify(c.input).slice(0, 3000), turn };
        open.set(c.id, call);
        out.calls.push(call);
      }
      if (!seen.has(m.message.id)) {
        seen.add(m.message.id);
        const u = m.message.usage, all = u.input_tokens + u.cache_read_input_tokens + u.cache_creation_input_tokens;
        out.tokens_in += all;
        out.first ??= all;
        out.context = Math.max(out.context, all);
        out.turns++;
      }
    }
    if (m.type === 'user' && Array.isArray(m.message.content)) for (const c of m.message.content) {
      const call = c.type === 'tool_result' && open.get(c.tool_use_id);
      if (!call) continue;
      const parts = Array.isArray(c.content) ? c.content : [{ type: 'text', text: String(c.content) }], text = parts.map((x) => x.text || '').join('');
      Object.assign(call, { chars: text.length, images: parts.filter((x) => x.type === 'image').length });
      if (c.is_error) call.error = text.slice(0, 400);
      if (/exceeds maximum allowed tokens|Output has been saved to/i.test(text)) call.cut = true;
    }
    if (m.type === 'result') {
      Object.assign(out, { said: m.result || '', usd: m.total_cost_usd, tokens_out: Object.values(m.modelUsage
        || {}).reduce((n, u) => n + u.outputTokens, 0) });
      if (m.is_error || m.subtype !== 'success') out.failed = m.subtype + ' ' + (m.result || '').slice(0, 200);
      if (out.failed) return p.stdin.end();
      const now = turns[turn++], next = turns[turn];
      if (now.check) {
        w.now = await look(w);
        out.checks.push(...now.check(w, out.said).map(([what, ok]) => [`${turn}. ${what}`, !!ok]));
      }
      if (!next) return p.stdin.end();
      await next.before?.(w);
      say(next.ask);
    }
  };
  const done = (async () => { for await (const line of readline.createInterface({ input: p.stdout })) { try { await hear(JSON.parse(line));
    } catch (e) { errors += e; } } })();
  say(about(w) + (typeof turns[0].ask === 'function' ? turns[0].ask(w) : turns[0].ask));
  return new Promise((r) => p.on('close', async (code) => {
    clearTimeout(late);
    await done;
    if (code && !out.failed) out.failed = `ended with ${code}: ${errors.slice(-300)}`;
    r({ ...out, seconds: (Date.now() - started) / 1000 });
  }));
}

async function one({ task, size, model, trial }) {
  const w = await prepare(size);
  try {
    await task.before?.(w);
    const r = await assistant(w, task, model);
    w.now = await look(w);
    const checks = [...r.checks, ...(r.failed ? [['it finished', false]] : task.check(w, r.said).map(([what, ok]) => [what, !!ok]))];
    const passed = checks.every((c) => c[1]);
    return { label: args.label || 'now', task: task.name, kind: task.kind, lacked: !!task.lacked, size, model, trial, passed,
      wrong: checks.filter((c) => !c[1]).map((c) => c[0]), ...r, checks: checks.length };
  } finally {
    await w.end();
  }
}

(async () => {
  const out = args.out || path.join(os.tmpdir(), 'agent-board'), file = path.join(out, `${args.label || 'now'}.jsonl`);
  fs.mkdirSync(out, { recursive: true });
  board.build();
  const chosen = args.tasks ? [...tasks, ...long].filter((t) => args.tasks.split(',').includes(t.name)) : tasks, jobs = [];
  for (let trial = 1; trial <= +(args.trials || 1); trial++) for (const model of list(args.models, ['sonnet'])) {
    for (const size of list(args.sizes, ['S', 'L'])) for (const task of chosen) jobs.push({ task, size, model, trial });
  }
  console.log(`${jobs.length} jobs -> ${file}`);
  let n = 0;
  const worker = async () => {
    for (let j; (j = jobs.shift());) {
      const r = await one(j).catch((e) => ({ label: args.label, task: j.task.name, size: j.size, model: j.model, trial: j.trial, passed: false,
        wrong: ['the eval itself'], failed: String(e.stack || e), calls: [] }));
      if (/hit your .*limit/.test(r.failed)) {   // says nothing of the board
        if (jobs.length) console.log(`stopped, ${jobs.length + 1} jobs left: ${r.failed.slice(0, 160)}`);
        jobs.length = 0;
        return;
      }
      fs.appendFileSync(file, JSON.stringify(r) + '\n');
      const took = `${r.calls.length} calls, ${Math.round((r.tokens_in || 0) / 1000)}k in, $${(r.usd || 0).toFixed(3)}, ${Math.round(r.seconds || 0)} s`;
      const wrong = r.passed ? '' : `  (${r.wrong.join('; ')}${r.failed ? ': ' + r.failed.slice(0, 160) : ''})`;
      console.log(`${++n} ${r.passed ? 'pass' : 'FAIL'}  ${r.size} ${r.model}  ${r.task}: ${took}${wrong}`);
    }
  };
  await Promise.all(Array.from({ length: +(args.parallel || 6) }, worker));
  for (const o of await Promise.all(originals.values())) await erase(o.dir);
})();

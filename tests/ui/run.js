// Runs the board's browser tests: node run.js [names...]   (see README.md)
const { spawn, spawnSync } = require('child_process'); const fs = require('fs'), net = require('net'), os = require('os'), path = require('path');
const ROOT = path.resolve(__dirname, '../..'), OUT = path.join(__dirname, 'out');

const LARGE = { large: true }, ELEMENTS = { env: { ELEMENTS: '1' } };
const SUITES = {
  'generate-video': ELEMENTS, 'two-pages': ELEMENTS, references: ELEMENTS, 'board-pages': ELEMENTS, 'sign-in': ELEMENTS,
  timeline: ELEMENTS, fullscreen: ELEMENTS, 'drawn-nearby': ELEMENTS, players: ELEMENTS, zones: ELEMENTS,
  'webgpu-mouse': { ...LARGE, file: 'webgpu', arg: 'mouse' }, 'webgpu-look': { ...LARGE, file: 'webgpu', arg: 'look' },
  'webgpu-touch': { ...LARGE, file: 'webgpu', arg: 'touch' }, 'webgpu-zones': { ...LARGE, file: 'webgpu', arg: 'zones' },
  'webgpu-http': { file: 'webgpu', arg: 'http' },
  phone: { ...LARGE, ...ELEMENTS }, 'phone-memory': LARGE,
};
// These measure how it moves: a few at a time, after the others.
const TIMED = ['webgpu-mouse', 'webgpu-look', 'webgpu-touch', 'webgpu-zones', 'phone', 'phone-memory'];
const LIMIT = 90e3;

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const port = () => new Promise((r) => { const s = net.createServer().listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => r(p)); }); });
const running = new Set();
function start(cmd, args, o) { const p = spawn(cmd, args, o); running.add(p); p.on('exit', () => running.delete(p)); return p; }
async function answers(url) { for (let i = 0; i < 100; i++) { try { await fetch(url); return; } catch { await wait(100); } } throw Error('nothing answers at ' + url); }

(async () => {
  const asked = process.argv.slice(2), names = asked.length ? asked : Object.keys(SUITES);
  for (const n of names) if (!SUITES[n]) { console.error(`No test "${n}". There are: ${Object.keys(SUITES).join(', ')}`); process.exit(2); }
  const built = spawnSync('cargo', ['build'], { cwd: ROOT, stdio: ['ignore', 'inherit', 'inherit'] });
  if (built.status !== 0) process.exit(1);
  // Everything in a folder of its own: never the real boards, settings or key.
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'moodboard-ui-')), bin = path.join(tmp, 'moodboard');
  fs.copyFileSync(path.join(ROOT, 'target/debug/moodboard'), bin);
  fs.rmSync(OUT, { recursive: true, force: true }); fs.mkdirSync(OUT);
  const tidy = () => { for (const p of running) p.kill('SIGKILL'); fs.rmSync(tmp, { recursive: true, force: true }); };
  process.on('SIGINT', () => { tidy(); process.exit(130); });

  const api = await port(), auth = await port();
  start('python3', [path.join(__dirname, 'mock-openrouter.py'), api, path.join(OUT, 'mock.log')], { stdio: 'ignore' });
  start('python3', [path.join(__dirname, 'mock-sign-in.py'), auth], { stdio: 'ignore' });
  const serve = async (name, library) => {
    const p = await port(), config = path.join(tmp, name, 'config'); fs.mkdirSync(config, { recursive: true }); fs.mkdirSync(library, { recursive: true });
    const env = { ...process.env, XDG_CONFIG_HOME: config, OPENROUTER_BASE_URL: 'http://127.0.0.1:' + (name === 'sign-in' ? auth : api), OPENROUTER_API_KEY: 'testkey', MOODBOARD_POLL_MS: '700' };
    if (name === 'sign-in') delete env.OPENROUTER_API_KEY;
    const log = fs.openSync(path.join(OUT, name + '.server.log'), 'w');
    const server = start(bin, ['--no-open', '--port', p, '--library', library], { env, stdio: ['ignore', log, log] });
    await answers(`http://127.0.0.1:${p}/api/state`);
    return { server, port: p, config, base: 'http://127.0.0.1:' + p };
  };

  const large = path.join(tmp, 'large');
  if (names.some((n) => SUITES[n].large)) {
    const s = await serve('seed', large); await require('./seed').seed(s.base);
    await fetch(s.base + '/api/close', { method: 'POST' }); await wait(500);
    s.server.kill(); await new Promise((r) => s.server.on('exit', r));
  }

  let failed = 0, passed = 0;
  async function run(name) {
    const t = SUITES[name], library = path.join(tmp, name, 'library'), out = path.join(OUT, name); fs.mkdirSync(out);
    if (t.large) fs.cpSync(large, library, { recursive: true });
    const s = await serve(name, library);
    if (t.large) await fetch(s.base + '/api/open', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"name":"large"}' });
    const lan = Object.values(os.networkInterfaces()).flat().find((i) => !i.internal && i.family === 'IPv4')?.address;
    if (t.arg === 'http' && !lan) { console.log(`- ${name}: skipped, no network address to open`); s.server.kill(); return; }
    const env = { ...process.env, BASE: s.base, PORT: s.port, AUTH: 'http://127.0.0.1:' + auth, LIBRARY: library, CONFIG: s.config, OUT: out, LAN: `http://${lan}:${s.port}`, ...t.env };
    const at = Date.now(), p = start(process.execPath, [path.join(__dirname, (t.file || name) + '.js'), ...(t.arg ? [t.arg] : [])], { env });
    let said = '', late = false; for (const o of [p.stdout, p.stderr]) o.on('data', (d) => { said += d; });
    const timer = setTimeout(() => { late = true; p.kill('SIGKILL'); }, LIMIT);
    const code = await new Promise((r) => p.on('close', r)); clearTimeout(timer); s.server.kill();
    fs.writeFileSync(path.join(OUT, name + '.txt'), said);
    const lines = said.split('\n'), good = lines.filter((l) => l.startsWith('ok ')).length, bad = lines.filter((l) => /^(FAIL|CRASH)/.test(l));
    if (late) bad.push(`took longer than ${LIMIT / 1000} s`); else if (code && !bad.length) bad.push('ended with ' + code + ': ' + said.slice(-600)); else if (!good) bad.push('checked nothing');
    passed += good; failed += bad.length;
    console.log(`${bad.length ? '✗' : '✓'} ${name}: ${good} ok, ${Math.round((Date.now() - at) / 1000)} s`);
    for (const b of bad) console.log('    ' + b.slice(0, 600));
  }
  const pool = async (list, n) => { list = [...list]; await Promise.all([...Array(n)].map(async () => { while (list.length) await run(list.shift()); })); };
  const many = Math.max(1, Math.floor(os.cpus().length / 2));
  try {
    await pool(names.filter((n) => !TIMED.includes(n)), Math.min(10, many));
    await pool(names.filter((n) => TIMED.includes(n)), Math.max(1, Math.min(3, Math.floor(many / 2))));
  } finally { tidy(); }
  console.log(failed ? `\n${failed} failed, ${passed} ok. What each said is in ${path.relative(process.cwd(), OUT) || '.'}` : `\nAll ${passed} ok.`);
  process.exit(failed ? 1 : 0);
})().catch((e) => { for (const p of running) p.kill('SIGKILL'); console.error(e); process.exit(1); });

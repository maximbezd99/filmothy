// Builds and starts the board for tests, with its own folders: never the real boards,
// settings or key.
const { spawn, spawnSync } = require('child_process'), fs = require('fs'), net = require('net'), path = require('path');
const ROOT = path.resolve(__dirname, '../..');
// $MOODBOARD_BIN: one that's built already (cargo test sets it).
const BIN = process.env.MOODBOARD_BIN || path.join(ROOT, 'target/debug/moodboard' + (process.platform === 'win32' ? '.exe' : ''));

exports.BIN = BIN;
exports.build = () => {
  if (process.env.MOODBOARD_BIN) return BIN;
  const r = spawnSync('cargo', ['build', '--quiet'], { cwd: ROOT, stdio: ['ignore', 'inherit', 'inherit'] });
  if (r.status !== 0) throw Error('the board doesn’t build');
  return BIN;
};

exports.freePort = () => new Promise((r) => { const s = net.createServer().listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => r(p)); }); });

/// The environment it runs in. `key`: an OpenRouter key, or none.
exports.envFor = ({ config, openrouter, key, pollMs = 700 }) => {
  const env = { ...process.env, XDG_CONFIG_HOME: config, OPENROUTER_BASE_URL: openrouter, OPENROUTER_API_KEY: key || '', MOODBOARD_POLL_MS: String(pollMs) };
  // (where it isn't XDG: macOS and Windows)
  if (process.platform !== 'linux') Object.assign(env, { HOME: config, USERPROFILE: config, APPDATA: config, LOCALAPPDATA: config });
  delete env.MOODBOARD_LIBRARY;
  return env;
};

/// -> { process, port, base, stop() }
exports.serve = async ({ bin = BIN, library, log, args = [], ...env }) => {
  const port = await exports.freePort();
  for (const d of [library, env.config]) fs.mkdirSync(d, { recursive: true });
  const to = log ? fs.openSync(log, 'a') : 'ignore';
  const p = spawn(bin, ['--no-open', '--port', port, '--library', library, ...args], { env: exports.envFor(env), stdio: ['ignore', to, to] });
  const gone = new Promise((r) => p.on('exit', r)), base = 'http://127.0.0.1:' + port;
  for (let i = 0; ; i++) {
    if (await fetch(base + '/api/state').then((r) => r.ok, () => false)) break;
    if (i > 100 || p.exitCode !== null) { p.kill('SIGKILL'); throw Error('the board didn’t start'); }
    await new Promise((r) => setTimeout(r, 50));
  }
  return { process: p, port, base, stop: () => { p.kill(); return gone; } };
};

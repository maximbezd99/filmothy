// Whether the built app opens its window and shows a page in it: node tests/app/window.js <the app's program>
// It takes this for a board that's already running, so what it shows is the page below.
const http = require('http'), { spawn } = require('child_process');

const program = process.argv[2], WITHIN = 60e3;   // ms: a web view's first start is slow
const PAGE = `<!doctype html><script>
  fetch('/shown', { method: 'POST', body: JSON.stringify({ app: !!window.ipc, webgpu: !!navigator.gpu, browser: navigator.userAgent }) });
</script>`;

const late = (ms, what) => new Promise((_, no) => setTimeout(() => no(Error(`${what} within ${ms / 1000} s`)), ms));
const ended = (p) => new Promise((done, no) => { p.on('error', no); p.on('exit', done); });

let shown;
const page = new Promise((r) => { shown = r; });
const server = http.createServer(async (req, res) => {
  let body = '';
  for await (const piece of req) body += piece;
  if (req.url === '/shown') shown(JSON.parse(body));
  res.setHeader('content-type', req.url === '/' ? 'text/html' : 'application/json');
  res.end(req.url === '/' ? PAGE : '{"rev":1}');
});

server.listen(0, '127.0.0.1', async () => {
  const open = () => spawn(program, ['--port', server.address().port], { stdio: 'inherit' });
  const app = open(), closed = ended(app).then((code) => { throw Error(`the app ended (${code})`); });
  closed.catch(() => {});
  try {
    const said = await Promise.race([page, closed, late(WITHIN, 'the window showed nothing')]);
    if (!said.app) throw Error(`shown, but not by the app: ${JSON.stringify(said)}`);
    console.log('The window shows its page:', said);
    if (process.platform === 'win32') {
      const code = await Promise.race([ended(open()), closed, late(20e3, 'opened again, it didn’t leave it to the first')]);
      if (code !== 0) throw Error(`opened again, it ended with ${code}`);
      console.log('Opened again, it leaves it to the first window.');
    }
    app.kill();
    process.exit(0);
  } catch (e) {
    console.log(`::error::${e.message}`);
    app.kill();
    process.exit(1);
  }
});

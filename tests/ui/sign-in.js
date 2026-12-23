// Signing in with OpenRouter, against a stand-in.
const fs = require('fs'), path = require('path');
const { BASE, api, errors, chromium, ok, openBoard, request, run, shot } = require('./browser');

const KEY_FILE = path.join(process.env.CONFIG, 'moodboard/openrouter.key');
const OVER_THE_NETWORK = '127.0.0.2';   // not 'localhost', but somewhere WebGPU is allowed

run(async () => {
  const browser = await chromium.launch();
  const context = await browser.newContext({ viewport: { width: 1000, height: 800 }, colorScheme: 'dark' });
  const open = async (host) => {
    const page = await context.newPage();
    page.setDefaultTimeout(8000);
    page.on('pageerror', (e) => errors.push(e.message));
    await openBoard(page, `http://${host}:${process.env.PORT}`);
    return page;
  };
  const signInButton = '.modal .btn.dark';
  const openSignIn = async (page) => {
    const opened = context.waitForEvent('page');
    await page.click(signInButton);
    const signIn = await opened;
    await signIn.waitForSelector('#ok, #c');
    return signIn;
  };

  let page = await open('127.0.0.1');
  await page.route('**/api/settings', (route) => route.fulfill({ status: 500, json: { error: 'no answer' } }));
  await page.evaluate(() => moodboard.connectModal());
  await page.waitForFunction(() => /Can’t check: no answer/.test(document.querySelector('.key-status').textContent));
  ok('when the key can’t be checked, it says so', true);
  await page.unroute('**/api/settings');
  await page.keyboard.press('Escape');
  await page.evaluate(() => moodboard.connectModal());
  await page.waitForTimeout(400);
  await shot(page, '50-connect');
  const buttons = await page.$$eval('.connect-row .btn', (found) => found.map((button) => button.textContent));
  ok('one sign-in offered, no Kling',
    buttons.filter((text) => text === 'Sign in').length === 1 && !/kling/i.test(await page.textContent('body')));

  await page.click('.connect-row .btn:text-is("Sign in") >> nth=0');
  await page.waitForSelector('.sign .modal-title');
  await page.waitForTimeout(400);
  await shot(page, '53-or');
  let signIn = await openSignIn(page);
  await signIn.click('#no');
  await signIn.waitForSelector('h1');
  ok('denied page', /Not connected/.test(await signIn.textContent('h1')));
  await page.waitForSelector('.sign-error:has-text("access_denied")');
  ok('denied: says so, can retry', true);
  signIn = await openSignIn(page);
  await signIn.click('#ok').catch(() => {});   // (it closes itself)
  await page.waitForFunction(() => /Connected …1234/.test(document.body.textContent));
  ok('OpenRouter connected by itself', fs.readFileSync(KEY_FILE, 'utf8').trim() === 'sk-or-signed1234');
  ok('no tokens in settings', !/at\d|rt\d|signed/.test(JSON.stringify(await api('GET', '/api/settings'))));

  page = await open(OVER_THE_NETWORK);
  await page.evaluate(() => moodboard.signInModal());
  signIn = await openSignIn(page);
  const code = await signIn.textContent('#c');
  await signIn.close();
  await page.fill('.modal .field', 'wrong');
  await page.click(signInButton);
  await page.waitForFunction(() => document.querySelector('.sign-error').textContent);
  ok('wrong code explained', true, await page.textContent('.sign-error'));
  await page.fill('.modal .field', code);
  await page.click(signInButton);
  await page.waitForFunction(() => moodboard.$('#modal-root').hidden);
  ok('OpenRouter by code', true);

  const kling = await Promise.all([
    fetch(BASE + '/api/kling/account'), fetch(BASE + '/oauth/kling'),
    request('POST', '/api/connect/kling/start', { origin: 'http://localhost' }),
  ]);
  ok('Kling routes gone', kling.every((response) => response.status === 404));
  ok('no errors', !errors.length, errors);
});

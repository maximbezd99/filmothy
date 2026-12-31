// Signing in to Filmothy itself, on a server that asks for it.
const { spawnSync } = require('child_process'), path = require('path');
const board = require('../lib/board'), { errors, newPage, ok, openBoard, run, shot } = require('./browser');

const env = { config: path.join(process.env.CONFIG, 'account'), openrouter: process.env.AUTH };
const LIBRARY = path.join(process.env.LIBRARY, '..', 'account'), PASSCODE = 'correct horse', DARK = { colorScheme: 'dark' };
const auth = (args, input) => spawnSync(board.BIN, ['auth', ...args], { env: board.envFor(env), input, encoding: 'utf8' });

const asks = (page) => page.waitForSelector('input[name=passcode]').then(() => true, () => false);
const shows = (page, name) => page.waitForFunction((n) => window.filmothy?.board?.name === n, name).then(() => true, () => false);
const signIn = async (page, passcode) => {
  await page.fill('input[name=username]', 'marta');
  await page.fill('input[name=passcode]', passcode);
  await page.click('button');
};

run(async () => {
  auth(['set', 'marta'], PASSCODE + '\n');
  let server = await board.serve({ library: LIBRARY, ...env });
  const made = await fetch(server.base + '/api/boards', {
    method: 'POST', headers: { 'content-type': 'application/json', authorization: 'Bearer ' + auth(['key']).stdout.trim() }, body: '{"name":"Storm"}',
  });
  const { id } = await made.json();

  const page = await newPage({ viewport: { width: 1000, height: 800 }, ...DARK });
  await page.goto(`${server.base}/#${id}`);
  ok('it asks who you are', await asks(page));
  await shot(page, '60-sign-in');
  await signIn(page, 'wrong wrong');
  ok('a wrong passcode: it says so', await page.waitForSelector('.error').then(() => true, () => false));
  ok('and keeps the username', await page.inputValue('input[name=username]') === 'marta');
  await signIn(page, PASSCODE);
  ok('then it shows the board from the address', await shows(page, 'Storm'));

  await page.evaluate(() => filmothy.connectModal());
  await page.waitForSelector('.key-status >> text=marta');
  await shot(page, '61-signed-in');
  await page.click('.btn:text-is("Sign out")');
  ok('signed out: it asks again', await asks(page));
  await signIn(page, PASSCODE);
  ok('and leads back to the board', await shows(page, 'Storm'));

  await server.stop();
  auth(['set', 'marta'], 'another passcode\n');
  server = await board.serve({ library: LIBRARY, ...env, port: server.port });
  ok('an open page asks by itself once the passcode is another', await asks(page));
  await signIn(page, 'another passcode');
  ok('and goes on with the new one', await shows(page, 'Storm'));

  const phone = await newPage({ viewport: { width: 390, height: 780 }, isMobile: true, hasTouch: true });
  await phone.goto(server.base);
  await shot(phone, '62-phone');
  await signIn(phone, 'another passcode');
  await openBoard(phone, `${server.base}/#${id}`);
  ok('on a phone', await shows(phone, 'Storm'));
  await server.stop();
  ok('no errors', !errors.length, errors);
});

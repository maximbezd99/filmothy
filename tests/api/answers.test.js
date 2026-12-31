// What tools answer stays short however much is on the board. How soon they do is in benches/answers/answers.js.
const test = require('node:test'), assert = require('node:assert/strict');
const { answers } = require('../lib/answers');

for (const size of ['S', 'XL']) {
  test(`every answer within its limit, and no unknown argument taken, on a board of size ${size}`, async () => {
    const { rows, wrong } = await answers(size);
    const long = rows.filter((r) => r.most && r.chars > r.most).map((r) => `${r.what} answers with ${r.chars} characters, over ${r.most}`);
    assert.deepEqual([...wrong, ...long], []);
  });
}

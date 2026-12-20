# Tests

| | Run | Takes |
| --- | --- | --- |
| [`api`](api) | `node --test tests/api/*.test.js` | about 15 s |
| [`ui`](ui/README.md) | `node run.js` in `tests/ui` | about 2 minutes |

**`api`** tests what the REST API and MCP answer, against a running server. It needs Node 18 or
newer and nothing else. One file: `node --test tests/api/items.test.js`; one test: add
`--test-name-pattern "part of its name"`.

**`ui`** uses the board in a headless browser, with mouse, touch and keyboard.

Both build the board first. Neither touches your boards, settings or key, or costs anything: each
test file has its own server, port and temporary folder, and `lib/openrouter.js` stands in for
OpenRouter.

There are no unit tests in the Rust code: what it does is tested from outside, here.

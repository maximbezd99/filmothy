# Browser tests

They start the board, open it in a headless browser and use it the way people do: mouse, touch and
keyboard, also while an agent changes it. What the API and MCP answer is tested in `../api`.

## Once

Needs Node 18 or newer.

```sh
cd tests/ui
npm ci
npx --yes playwright install chromium-headless-shell
```

## Run

```sh
node run.js                  # all of them, a minute or two
node run.js zones phone      # only some
```

It builds the board first and ends with an error if anything failed. What each test said, the
server logs and some pictures are in `out/`. `CHROME=/path/to/chrome` picks another browser.

Nothing here touches your boards, settings or key, or costs anything: each test has its own server,
port and temporary folder, and `../lib/openrouter.js` stands in for OpenRouter.

## What's here

| File | |
| --- | --- |
| `run.js` | Starts everything; the list of tests is at the top. |
| `browser.js` | The browser, with WebGPU done by the processor. |
| `seed.js` | Makes the large board: 658 items in 19 zones. |
| `webgpu.js`, `phone.js`, `phone-memory.js` | Drawing, moving and memory use on the large board. |
| the others | One part of the board each; the first line says which. |

The graphics card is emulated, so frame times here say nothing about a real device, and what a
real iPhone does when memory runs out can't be seen. Try larger changes to drawing on a phone too.

A test prints `ok` or `FAIL` and what it saw for each check. On a very busy computer one can fail
because something took too long: run it again by itself.

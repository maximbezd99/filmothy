// Extension points: where the board's parts (tags, pages, zones, videos, search,
// the graphics card…) plug into what happens on it. main.js installs them in a fixed
// order, which is the order they run in (and the order of the toolbar's buttons).

export const hooks = {
  itemTools: [],    // (inner, item, node): add buttons to an item's toolbar (before Remove)
  itemRender: [],   // (node, item): called whenever an item is drawn or updated
  boardShown: [],   // (board): a board was opened (or reloaded from another tab/app)
  pageShown: [],    // (board): another page of the board is now shown
  busy: [],         // (): ids of items that updates from outside must leave alone for now
  locked: [],       // (locked): the board was locked or unlocked
  genControls: [],  // (): the generate panel's controls were redrawn (model changed, opened…)
  synced: [],       // (reply): the server said how things are (POST /api/sync)
  dragging: [],     // (item, clientX, clientY): an item is being dragged over the board
  viewSettled: [],  // (): the board stopped moving or zooming (what's shown may want sharper pictures)
  dropped: [],      // (item, clientX, clientY) -> true if it was taken (e.g. onto a timeline): it goes back where it was
};

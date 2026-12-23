// Where a lower layer calls a higher one. main.js installs the parts in a fixed order,
// which is the order their hooks run in (and the order of the buttons in an item's toolbar).

export const hooks = {
  itemTools: [],     // (inner, item, node): add buttons to an item's toolbar
  itemRender: [],    // (node, item): an item's element was drawn or updated
  itemPlaced: [],    // (): an item lies somewhere else, or its height is known better
  boardOpened: [],   // (): another board is shown now
  boardShown: [],    // (board): a board was opened, or changed by someone else
  pageCleared: [],   // (): the page's items are about to be put anew
  pageShown: [],     // (board): another page of the board is shown
  boardGone: [],     // (name): the board that was shown was deleted
  boardsChanged: [], // (): something in the library changed, while no board is shown
  screen: [],        // (screen): add to what the server is told of what's shown
  received: [],      // (board): what the server sent, before it's shown: put back what's newer here
  busy: [],          // () -> ids of items that updates from outside must leave alone for now
  unfinished: [],    // () -> true if reloading the page now would lose something
  synced: [],        // (reply): the server said how things are (POST /api/sync)
  locked: [],        // (locked): the board was locked or unlocked
  content: [],       // () -> boxes { x0, y0, x1, y1 } that count as content besides the items
  viewMoved: [],     // (starts): the board moves or zooms, once a frame; `starts`: it was at rest before
  viewSettled: [],   // (): the board stopped moving or zooming
  hovered: [],       // (id): this item is pointed at now, or none (null)
  offItems: [],      // (x, y): the pointer is there, on no item (no x, y: it isn't) -> true if something else is there
  selected: [],      // (id, before): another item is selected now, or none (null)
  dragging: [],      // (item, clientX, clientY): an item is being dragged over the board
  dropped: [],       // (item, clientX, clientY) -> true if it was taken: it goes back where it was
  tagsChanged: [],   // (): a tag was changed or deleted
  genControls: [],   // (): the generate panel's controls were redrawn
  signedOut: [],     // (): the OpenRouter key was removed
};

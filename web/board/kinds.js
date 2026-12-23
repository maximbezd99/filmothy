// What each kind of item (text, image, video, audio, timeline) does with its element. main.js
// fills this in, so that the board needs to know none of them:
//
//   build(node, it) -> what goes in the item's element    update(node, it): make it look like the item
//   shown?(node, it): it's back on the page               sharpen?(node, it): as sharp as it's shown now
//   use?(node): it's pointed at or selected               used?(node) -> true: it keeps its element
//   ownElement?: true if one that's pointed at or selected is shown by its element, not by its card

export const kinds = {};

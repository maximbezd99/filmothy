// The board that's shown is in the page's address, by its id (`/#k3f9x2`): a reload, a link and the browser's back button
// lead to it, whatever it's called by then.

const LAST = 'board';

export const boardInAddress = () => location.hash.slice(1) || null;

// Without a board in it, the address leads to the one shown last in this browser, or home if that's where this tab was.
export function boardToShow() {
  if (boardInAddress() || history.state?.home) return boardInAddress();
  try { return localStorage.getItem(LAST); } catch { return null; }
}

// `id`: null for home.
export function sayInAddress(id) {
  if (id) try { localStorage.setItem(LAST, id); } catch {}
  const was = boardInAddress();
  if (id ? id === was : history.state?.home) return;
  const there = [{ home: !id }, '', id ? '#' + id : location.pathname];
  if (!was && !history.state) history.replaceState(...there); else history.pushState(...there);
}

// `go()`: the user went to another address.
export const onAddress = (go) => addEventListener('popstate', go);

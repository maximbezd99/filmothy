// Every timeline on the page, to find by item or by element.

// Weak, so that a timeline taken off the board can be freed.
const built = new Set();

export const register = (ctl) => built.add(new WeakRef(ctl));

function* all() {
  for (const r of built) {
    const ctl = r.deref();
    if (ctl) yield ctl; else built.delete(r);
  }
}

export const timelines = () => [...all()].filter((c) => c.box.isConnected);

// Also finds one that isn't on the board yet.
export const ctlIn = (node) => [...all()].find((c) => node.contains(c.box)) || null;

export const ctlAt = (target) => timelines().find((c) => c.box.contains(target)) || null;

export const ctlOf = (id) => timelines().find((c) => c.id === id) || null;

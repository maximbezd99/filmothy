// Every icon: the inside of a 24×24 SVG, drawn with a 1.6 px line.

const ICONS = {
  arrowLeft: '<path d="M19 12H5M11 18l-6-6 6-6"/>',
  type: '<path d="M5 7V5.5h14V7M12 5.5v13M9 18.5h6"/>',
  image: '<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><circle cx="9" cy="9" r="1.6"/><path d="m20.5 15-4.5-4.5L5 20.5"/>',
  link: '<path d="M10 13.5a4.5 4.5 0 0 0 6.8.5l2.7-2.7a4.5 4.5 0 0 0-6.4-6.4l-1.5 1.5"/>'
    + '<path d="M14 10.5a4.5 4.5 0 0 0-6.8-.5l-2.7 2.7a4.5 4.5 0 0 0 6.4 6.4l1.5-1.5"/>',
  cut: '<circle cx="6.5" cy="7" r="2.5"/><circle cx="6.5" cy="17" r="2.5"/><path d="M8.6 8.4 19 17M8.6 15.6 19 7"/>',
  film: '<rect x="3.5" y="4.5" width="17" height="15" rx="2.5"/><path d="M3.5 9.5h17M3.5 14.5h17M8 4.5v15M16 4.5v15"/>',
  palette: '<path d="M12 3.8a8.2 8.2 0 1 0 0 16.4c1.4 0 2-.9 2-1.9 0-1.5-1.2-1.7-1.2-3 0-1 .8-1.7 1.9-1.7'
    + 'h2.3c1.9 0 3.2-1.3 3.2-3.1 0-3.8-3.7-6.7-8.2-6.7Z"/>'
    + '<circle cx="8" cy="12" r=".9"/><circle cx="10" cy="8" r=".9"/><circle cx="14.5" cy="7.8" r=".9"/>',
  person: '<circle cx="12" cy="8" r="4"/><path d="M4.5 20c.7-4 3.7-6 7.5-6s6.8 2 7.5 6"/>',
  shuffle: '<path d="M4 7h3.500c4 0 5 10 9 10H20M4 17h3.500c1.5 0 2.6-1.4 3.5-3.200M13 9.700C13.9 8.2 15 7 16.5 7H20"/>'
    + '<path d="M17.5 4.5 20 7l-2.5 2.500M17.5 14.5 20 17l-2.5 2.5"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  minus: '<path d="M5 12h14"/>',
  trash: '<path d="M4 7h16M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13"/>',
  pencil: '<path d="M15.5 4.5a2.1 2.1 0 0 1 3 3L8 18l-4 1 1-4Z"/>',
  caption: '<path d="M4 7h16M4 12h16M4 17h9"/>',
  x: '<path d="M17 7 7 17M7 7l10 10"/>',
  info: '<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5M12 8h.01"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5V6a1.5 1.5 0 0 0-1.5-1.5H6A1.5 1.5 0 0 0 4.5 6v8A1.5 1.5 0 0 0 6 15.5h2.5"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>',
  lock: '<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8.5 10.5V7.5a3.5 3.5 0 0 1 7 0v3"/>',
  unlock: '<rect x="5" y="10.5" width="14" height="10" rx="2.5"/><path d="M8.5 10.5V7.5a3.5 3.5 0 0 1 6.8-1.2"/>',
  history: '<path d="M4.5 12a7.5 7.5 0 1 0 2.2-5.3L4.5 9"/><path d="M4.5 4.5V9H9"/><path d="M12 8v4.2l2.8 1.8"/>',
  sparkle: '<path d="M11 4.5 12.6 9 17 10.6l-4.4 1.6L11 16.7l-1.6-4.5L5 10.6 9.4 9Z"/><path d="m17.5 15 .7 1.8 1.8.7-1.8.7-.7 1.8-.7-1.8-1.8-.7 1.8-.7Z"/>',
  undo: '<path d="M9 14 4.5 9.5 9 5"/><path d="M4.5 9.5H15a4.5 4.5 0 0 1 0 9h-3.5"/>',
  redo: '<path d="m15 14 4.5-4.5L15 5"/><path d="M19.5 9.5H9a4.5 4.5 0 0 0 0 9h3.5"/>',
  eyeOff: '<path d="M4 4l16 16"/>'
    + '<path d="M10.3 6.2A9 9 0 0 1 12 6c4.8 0 8 4.2 8.6 6-.3.9-1.2 2.4-2.6 3.7M6.8 7.8C5 9 3.8 10.8 3.4 12c.6 1.8 3.8 6 8.6 6 1.5 0 2.9-.4 4-1"/>'
    + '<path d="M10 10a3 3 0 0 0 4 4"/>',
  tag: '<path d="M4 12.2V5.5A1.5 1.5 0 0 1 5.5 4h6.7a1.5 1.5 0 0 1 1 .4l6.9 6.9'
    + 'a1.5 1.5 0 0 1 0 2.1l-6.7 6.7a1.5 1.5 0 0 1-2.1 0l-6.9-6.9a1.5 1.5 0 0 1-.4-1Z"/>'
    + '<circle cx="8.6" cy="8.6" r="1.2"/>',
  dots: '<circle cx="6" cy="12" r=".6"/><circle cx="12" cy="12" r=".6"/><circle cx="18" cy="12" r=".6"/>',
  zone: '<path d="M4 8V5.5A1.5 1.5 0 0 1 5.5 4H8M16 4h2.5A1.5 1.5 0 0 1 20 5.5V8M20 16v2.5a1.5 1.5 0 0 1-1.5 1.5H16M8 20H5.5A1.5 1.5 0 0 1 4 18.5V16"/>'
    + '<path d="M9 12h6M12 9v6"/>',
  genDetails: '<rect x="3.5" y="3.5" width="17" height="17" rx="4"/><path d="m12 7.5 1.2 3.3 3.3 1.2-3.3 1.2L12 16.5l-1.2-3.3L7.5 12l3.3-1.2Z"/>',
  paperclip: '<path d="m20 11.5-7.8 7.8a5 5 0 0 1-7.1-7.1l8.3-8.3a3.3 3.3 0 0 1 4.7 4.7l-8.3 8.3a1.7 1.7 0 0 1-2.4-2.4l7.6-7.6"/>',
  pages: '<rect x="4.5" y="6.5" width="12" height="14" rx="2"/><path d="M8 3.5h9.5a2 2 0 0 1 2 2V17"/>',
  moveTo: '<rect x="3.5" y="5.5" width="12" height="14" rx="2"/><path d="M13 12.5h8m-3-3 3 3-3 3"/>',
  original: '<path d="M18 13.5v4a2 2 0 0 1-2 2H6.5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4"/><path d="M14 4.5h5.5V10M19.500 4.500l-8.500 8.500"/>',
  chevron: '<path d="m6 9.5 6 6 6-6"/>',
  video: '<rect x="3" y="6" width="12.5" height="12" rx="2.5"/><path d="m15.5 10.8 5-3v8.4l-5-3"/>',
  play: '<path d="M8 5.5v13l10.5-6.5Z" fill="currentColor"/>',
  pause: '<path d="M9 6v12M15 6v12" stroke-width="3"/>',
  sound: '<path d="M4.5 9.5v5h3l4.5 4v-13l-4.5 4Z"/><path d="M15.5 9a4.2 4.2 0 0 1 0 6M18 6.5a7.8 7.8 0 0 1 0 11"/>',
  expand: '<path d="M14 4.5h5.5V10M10 19.5H4.5V14M19.5 4.5 13.5 10.5M4.5 19.5l6-6"/>',
  mute: '<path d="M4.5 9.5v5h3l4.5 4v-13l-4.5 4Z"/><path d="m16 9.5 5 5M21 9.5l-5 5"/>',
  music: '<path d="M9 17.5V6l10-2v11.5"/><circle cx="6.5" cy="17.5" r="2.5"/><circle cx="16.5" cy="15.5" r="2.5"/><path d="M9 9.5l10-2"/>',
  eye: '<path d="M3.4 12c.6-1.8 3.8-6 8.6-6s8 4.2 8.6 6c-.6 1.8-3.8 6-8.6 6s-8-4.2-8.6-6Z"/><circle cx="12" cy="12" r="2.8"/>',
  headphones: '<path d="M4.5 16v-3.5a7.5 7.5 0 0 1 15 0V16"/><rect x="3.5" y="14" width="4" height="6" rx="1.5"/>'
    + '<rect x="16.5" y="14" width="4" height="6" rx="1.5"/>',
};

export const iconPaths = (name) => ICONS[name];

export function icon(name, size = 18) {
  return `<svg class="ic" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" ` +
    `stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name]}</svg>`;
}

export function fillIcons() {
  for (const e of document.querySelectorAll('[data-icon]')) {
    e.insertAdjacentHTML('afterbegin', icon(e.dataset.icon, e.dataset.size || 18));
  }
}

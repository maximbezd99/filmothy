// Times, lengths, prices and names, written for people.

export const plural = (n, one, many = one + 's') => `${n} ${n === 1 ? one : many}`;

export const sentence = (s) => (s ? s.charAt(0).toUpperCase() + s.slice(1) : s);

// "Edit text" -> "edit text"; words in capitals ("AI") stay as they are.
export const midSentence = (label) => String(label || 'change')
  .split(' ')
  .map((w) => (w.length > 1 && w === w.toUpperCase() ? w : w.toLowerCase()))
  .join(' ');

// "/home/ada/boards" -> "~/boards"
export const shortPath = (p, home) => (
  home && (p === home || p.startsWith(home + '/') || p.startsWith(home + '\\')) ? '~' + p.slice(home.length) : p
);

export function timeAgo(sec) {
  const d = Date.now() / 1000 - sec;
  if (d < 60) return 'just now';
  if (d < 3600) return plural(Math.floor(d / 60), 'minute') + ' ago';
  if (d < 86400) return plural(Math.floor(d / 3600), 'hour') + ' ago';
  const days = Math.floor(d / 86400);
  if (days === 1) return 'yesterday';
  if (days < 30) return `${days} days ago`;
  return new Date(sec * 1000).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });
}

export function timeLeft(until) {
  const s = until - Date.now() / 1000;
  if (s < 3600) return 'less than an hour left';
  return (s < 86400 ? plural(Math.ceil(s / 3600), 'hour') : plural(Math.ceil(s / 86400), 'day')) + ' left';
}

export const fmtDate = (sec) => new Date(sec * 1000).toLocaleString(undefined, {
  weekday: 'short', year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit',
});

// 5.04 -> "0:05"
export const clockTime = (s) => `${Math.floor(Math.round(s) / 60)}:${String(Math.round(s) % 60).padStart(2, '0')}`;

// 5.04 -> "0:05.0"
export function clockTenths(s) {
  const t = Math.max(0, Math.round(s * 10));
  return `${Math.floor(t / 600)}:${String(Math.floor(t / 10) % 60).padStart(2, '0')}.${t % 10}`;
}

// 12400 -> "12.4 s", 65000 -> "1 min 5 s"
export function fmtDuration(ms) {
  if (ms == null) return '';
  const s = ms / 1000;
  if (s < 10) return s.toFixed(1) + ' s';
  if (s < 60) return (Math.round(s * 10) / 10).toFixed(1) + ' s';
  const m = Math.floor(s / 60);
  return `${m} min ${Math.round(s - m * 60)} s`;
}

// 0.004 -> "$0.004", 0.04 -> "$0.04", 1.2 -> "$1.20"
export function fmtUsd(v) {
  if (v == null || !isFinite(v)) return '';
  if (v === 0) return '$0';
  if (v >= 1) return '$' + v.toFixed(2);
  if (v < 0.001) return '$' + Number(v.toPrecision(2)).toString();
  let s = v.toFixed(3).replace(/0+$/, '');
  if (s.split('.')[1].length < 2) s = v.toFixed(2);
  return '$' + s;
}

export const usd = (n) => '$' + (n >= 0.1 ? n.toFixed(2) : String(Number(n.toPrecision(2))));

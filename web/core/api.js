// Talking to the server (the REST API in src/api.rs), and the addresses of board files.

export async function request(method, path, body) {
  const opts = { method, headers: {} };
  if (body instanceof Blob) {
    opts.body = body;
    opts.headers['Content-Type'] = body.type || 'application/octet-stream';
  } else if (body !== undefined) {
    opts.body = JSON.stringify(body);
    opts.headers['Content-Type'] = 'application/json';
  }
  const res = await fetch(path, opts);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `Something went wrong (${res.status})`);
  return data;
}
export const api = request;

export const fileUrl = (file) => '/files/' + file.split('/').map(encodeURIComponent).join('/');
// An item's image address at a given width (0: full size). The server's `url`
// carries the file's version, which lets the browser keep the image for good.
export const imageUrl = (it, w) => {
  const base = it.url || fileUrl(it.file);
  return w ? base + (base.includes('?') ? '&' : '?') + 'w=' + w : base;
};
export const filesUrl = (rel, w) => fileUrl(rel) + (w ? '?w=' + w : '');

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

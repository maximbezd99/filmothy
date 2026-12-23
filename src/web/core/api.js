// Requests to the server (src/server/http), and the addresses of board files.

// An error the server answered with carries its `status`; one without never got an answer.
export async function request(method, path, body, { signal } = {}) {
  const opts = { method, headers: {}, signal };
  if (body instanceof Blob) {
    opts.body = body;
    opts.headers['Content-Type'] = body.type || 'application/octet-stream';
  } else if (body !== undefined) {
    opts.body = JSON.stringify(body);
    opts.headers['Content-Type'] = 'application/json';
  }
  const res = await fetch(path, opts);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw Object.assign(new Error(data.error || `Something went wrong (${res.status})`), { status: res.status });
  return data;
}
export const api = request;

// 502–504 is a proxy whose server is away for a moment.
export const unreached = (err) => !err.status || err.status === 502 || err.status === 503 || err.status === 504;

// `request`, sent again while it doesn't get through (about 40 s in all). Only for what's safe to
// make twice. `onRetry(n, err)`: before the n-th time again.
export async function retried(method, path, body, { tries = 12, onRetry } = {}) {
  for (let n = 0; ; n++) {
    try {
      return await request(method, path, body, { signal: AbortSignal.timeout?.(20e3) });
    } catch (err) {
      if (!unreached(err) || n + 1 >= tries) throw err;
      onRetry?.(n + 1, err);
      await sleep(Math.min(5000, 300 * 2 ** n) * (0.8 + Math.random() * 0.4));
    }
  }
}

export const dataBlob = async (url) => (await fetch(url)).blob();

export const itemUrl = (id) => '/api/items/' + encodeURIComponent(id);

export const fileUrl = (file) => '/files/' + file.split('/').map(encodeURIComponent).join('/');
export const filesUrl = (rel, w) => fileUrl(rel) + (w ? '?w=' + w : '');

// `url` at a given width; it may carry the file's version already.
export const atWidth = (url, w) => url + (url.includes('?') ? '&' : '?') + 'w=' + w;

export const imageUrl = (it, w) => {
  const base = it.url || fileUrl(it.file);
  return w ? atWidth(base, w) : base;
};

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Talking to the server (the REST API in src/api.rs), and the addresses of board files.

// An error the server answered with carries its `status`; one without (no answer) didn't get there,
// or its answer didn't come back. `signal`: to give up on it (say, after a while).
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

// Whether a failed request may not have got to the server, or its answer back: no answer at all,
// or a proxy's 502–504 (the server away for a moment).
export const unreached = (err) => !err.status || err.status === 502 || err.status === 503 || err.status === 504;

// `request`, sent again while it fails that way, waiting longer each time (0.3 s, doubling, at
// most 5 s: about 40 s in all); never when the server said no. Each try is given up on after 20 s
// (a link that hangs). `onRetry(n, err)`: before the n-th time again. Only for requests that are
// safe to make twice (an edit with a key, say).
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

export const fileUrl = (file) => '/files/' + file.split('/').map(encodeURIComponent).join('/');
// An item's image address at a given width (0: full size). The server's `url`
// carries the file's version, which lets the browser keep the image for good.
export const imageUrl = (it, w) => {
  const base = it.url || fileUrl(it.file);
  return w ? base + (base.includes('?') ? '&' : '?') + 'w=' + w : base;
};
export const filesUrl = (rel, w) => fileUrl(rel) + (w ? '?w=' + w : '');

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

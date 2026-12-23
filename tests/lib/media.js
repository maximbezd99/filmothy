// Videos made for the tests, and the sound in what the app makes.
const fs = require('fs'), os = require('os'), path = require('path'), { execFileSync } = require('child_process');
const { BIN } = require('./board');

let found;
// The one the board runs. Asked when first needed: the board may still have to be built.
const ff = () => found ??= path.join(execFileSync(BIN, ['ffmpeg', '--dir'], { encoding: 'utf8' }).trim(), 'ffmpeg');

// `picture` and `sound`: ffmpeg's lavfi sources.
function video(picture, sound, args = []) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'filmothy-video-')), out = path.join(dir, 'v.mp4');
  execFileSync(ff(), ['-v', 'error', '-f', 'lavfi', '-i', picture, '-f', 'lavfi', '-i', sound, ...args,
    '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', out]);
  const bytes = fs.readFileSync(out);
  fs.rmSync(dir, { recursive: true });
  return bytes;
}

// The samples of its sound, -1..1, channel by channel in turn.
function samples(media, { channels = 1, args = [] } = {}) {
  const how = ['-vn', '-ac', String(channels), '-ar', '48000', '-f', 'f32le', 'pipe:1'];
  const raw = execFileSync(ff(), ['-v', 'error', ...args, '-i', 'pipe:0', ...how], { input: media, maxBuffer: 1 << 28 });
  return new Float32Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length));
}

const tone = (s) => 0.36 * Math.sin(2 * Math.PI * 440 * s);

// `wave(s)`: the sample at `s` seconds, -1..1.
function wav(seconds, wave = tone) {
  const rate = 8000, n = seconds * rate, b = Buffer.alloc(44 + n * 2);
  b.write('RIFF', 0);
  b.writeUInt32LE(36 + n * 2, 4);
  b.write('WAVEfmt ', 8);
  b.writeUInt32LE(16, 16);         // the size of what describes it
  b.writeUInt16LE(1, 20);          // PCM
  b.writeUInt16LE(1, 22);          // one channel
  b.writeUInt32LE(rate, 24);
  b.writeUInt32LE(rate * 2, 28);   // bytes a second
  b.writeUInt16LE(2, 32);          // bytes a sample
  b.writeUInt16LE(16, 34);
  b.write('data', 36);
  b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(wave(i / rate) * 32767), 44 + i * 2);
  return b;
}

module.exports = { video, samples, wav };

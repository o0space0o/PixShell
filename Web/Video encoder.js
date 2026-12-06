// WebCodecs produces AVC samples. The MP4 writer below stores their decode and
// presentation times in separate tables and keeps encoded bytes in Blob parts.
const MOVIE_CLOCK = 120_000;
const MEDIA_BATCH_BYTES = 8 * 1024 * 1024;
const MAX_MEDIA_BYTES = 2_000_000_000;
const MAX_IN_FLIGHT_BYTES = 128 * 1024 * 1024;

const ascii = (text) => Uint8Array.from(text, (character) => character.charCodeAt(0));

function words(...values) {
  const bytes = new Uint8Array(values.length * 4);
  const view = new DataView(bytes.buffer);
  values.forEach((value, index) => view.setUint32(index * 4, value));
  return bytes;
}

function shorts(...values) {
  const bytes = new Uint8Array(values.length * 2);
  const view = new DataView(bytes.buffer);
  values.forEach((value, index) => view.setUint16(index * 2, value));
  return bytes;
}

function join(parts) {
  const bytes = new Uint8Array(parts.reduce((size, part) => size + part.byteLength, 0));
  let offset = 0;
  for (const part of parts) {
    bytes.set(part, offset);
    offset += part.byteLength;
  }
  return bytes;
}

function header(type, payloadSize) {
  return join([words(payloadSize + 8), ascii(type)]);
}

function box(type, ...parts) {
  return join([header(type, parts.reduce((size, part) => size + part.byteLength, 0)), ...parts]);
}

function fullBox(type, versionAndFlags, ...parts) {
  return box(type, words(versionAndFlags), ...parts);
}

const identity = words(0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000);

function sampleEntry(width, height, config) {
  const name = "PixShell H.264";
  const compressor = new Uint8Array(32);
  compressor[0] = name.length;
  compressor.set(ascii(name), 1);
  return box("avc1", new Uint8Array(6), shorts(1, 0, 0), words(0, 0, 0),
    shorts(width, height), words(0x0048_0000, 0x0048_0000, 0), shorts(1), compressor,
    shorts(24, 0xffff), box("avcC", config));
}

function compositionTable(samples, step) {
  const offsets = samples.map(({index}, decodeIndex) => (index - decodeIndex) * step);
  if (offsets.every((offset) => offset === 0)) return new Uint8Array();
  const runs = [];
  for (const offset of offsets) {
    const last = runs.at(-1);
    if (last && last[1] === offset) last[0] += 1;
    else runs.push([1, offset]);
  }
  // Version 1 interprets the uint32 bit patterns in this box as signed offsets.
  return fullBox("ctts", 0x0100_0000, words(runs.length, ...runs.flat()));
}

function movie({width, height, fps}, samples, config, dataOffset) {
  const step = MOVIE_CLOCK / fps;
  const duration = samples.length * step;
  const keyframes = samples.flatMap(({key}, index) => key ? [index + 1] : []);
  const sampleTable = box("stbl",
    fullBox("stsd", 0, words(1), sampleEntry(width, height, config)),
    fullBox("stts", 0, words(1, samples.length, step)),
    compositionTable(samples, step),
    fullBox("stss", 0, words(keyframes.length, ...keyframes)),
    fullBox("stsc", 0, words(1, 1, samples.length, 1)),
    fullBox("stsz", 0, words(0, samples.length, ...samples.map(({size}) => size))),
    fullBox("stco", 0, words(1, dataOffset)));
  const mediaInfo = box("minf",
    fullBox("vmhd", 1, words(0, 0)),
    box("dinf", fullBox("dref", 0, words(1), fullBox("url ", 1))),
    sampleTable);
  const media = box("mdia",
    fullBox("mdhd", 0, words(0, 0, MOVIE_CLOCK, duration), shorts(0x55c4, 0)),
    fullBox("hdlr", 0, words(0), ascii("vide"), words(0, 0, 0), ascii("PixShell video\0")),
    mediaInfo);
  return box("moov",
    fullBox("mvhd", 0, words(0, 0, MOVIE_CLOCK, duration, 0x0001_0000),
      shorts(0x0100, 0), words(0, 0), identity, words(0, 0, 0, 0, 0, 0, 2)),
    box("trak", fullBox("tkhd", 7, words(0, 0, 1, 0, duration, 0, 0), shorts(0, 0, 0, 0),
      identity, words(width * 65536, height * 65536)), media));
}

function configuration(description) {
  if (!description) return undefined;
  const bytes = ArrayBuffer.isView(description)
    ? new Uint8Array(description.buffer, description.byteOffset, description.byteLength)
    : new Uint8Array(description);
  if (bytes.length < 7 || bytes[0] !== 1) {
    throw new Error("The browser did not provide an MP4-compatible H.264 configuration.");
  }
  return bytes.slice();
}

export const frameTimestamp = (frame, fps) => Math.floor(frame * 1_000_000 / fps);

class Mp4 {
  constructor(settings) {
    this.settings = settings;
    this.expected = settings.seconds * settings.fps;
    this.presented = new Uint8Array(this.expected);
    this.samples = [];
    this.media = [];
    this.pending = [];
    this.pendingBytes = 0;
    this.bytes = 0;
    this.config = undefined;
  }

  flushMedia() {
    if (!this.pending.length) return;
    this.media.push(new Blob(this.pending));
    this.pending = [];
    this.pendingBytes = 0;
  }

  append(chunk, metadata) {
    const config = configuration(metadata?.decoderConfig?.description);
    if (config) {
      if (this.config && (config.length !== this.config.length || config.some((value, index) => value !== this.config[index]))) {
        throw new Error("The browser changed the H.264 configuration during recording.");
      }
      this.config = config;
    }
    const index = Math.round(chunk.timestamp * this.settings.fps / 1_000_000);
    if (!Number.isInteger(index) || index < 0 || index >= this.expected || this.presented[index] ||
        chunk.timestamp !== frameTimestamp(index, this.settings.fps)) {
      throw new Error("The browser returned an unexpected video frame timestamp.");
    }
    const key = chunk.type === "key";
    if (!this.samples.length && !key) throw new Error("The video did not start with a key frame.");
    const size = chunk.byteLength;
    if (size === 0) throw new Error("The video encoder returned an empty frame.");
    if (this.bytes + size > MAX_MEDIA_BYTES) {
      throw new Error("This MP4 exceeded the browser download limit. Choose a lower quality or a shorter duration.");
    }
    const data = new Uint8Array(size);
    chunk.copyTo(data);
    this.pending.push(data);
    this.pendingBytes += size;
    this.bytes += size;
    this.samples.push({index, key, size});
    this.presented[index] = 1;
    if (this.pendingBytes >= MEDIA_BATCH_BYTES) this.flushMedia();
  }

  finish() {
    if (!this.config) throw new Error("The browser did not provide an H.264 configuration.");
    if (this.samples.length !== this.expected) {
      throw new Error(`The browser encoded ${this.samples.length} of ${this.expected} frames. No MP4 was saved.`);
    }
    this.flushMedia();
    const ftyp = box("ftyp", ascii("isom"), words(512), ascii("isomiso2avc1mp41"));
    const mdat = header("mdat", this.bytes);
    return new Blob([ftyp, mdat, ...this.media,
      movie(this.settings, this.samples, this.config, ftyp.byteLength + mdat.byteLength)], {type: "video/mp4"});
  }
}

function avcLevel({width, fps}) {
  if (width >= 3840) return "33"; // 5.1
  if (width >= 2560) return fps === 60 ? "33" : "32"; // 5.1 or 5.0
  if (width >= 1920) return fps === 60 ? "2a" : "28"; // 4.2 or 4.0
  return fps === 60 ? "20" : "1f"; // 3.2 or 3.1
}

export function hasVideoEncoder() {
  return typeof globalThis.VideoEncoder?.isConfigSupported === "function" &&
    typeof globalThis.VideoFrame === "function";
}

export async function videoConfiguration(settings) {
  if (!hasVideoEncoder()) {
    throw new Error("MP4 export needs a browser with WebCodecs video encoding. PNG export is available separately.");
  }
  const {width, height, fps, bitrate} = settings;
  const config = {
    codec: `avc1.6400${avcLevel(settings)}`, width, height, bitrate, framerate: fps,
    latencyMode: "quality", hardwareAcceleration: "no-preference", avc: {format: "avc"},
  };
  const support = await VideoEncoder.isConfigSupported(config);
  if (!support.supported || support.config?.avc?.format !== "avc") {
    throw new Error(`This browser cannot encode H.264 MP4 at ${width} × ${height}, ${fps} fps. Choose a supported capture preset or use PixShell for Windows.`);
  }
  return config;
}

async function waitFor(operation, signal) {
  let abort;
  const interruption = new Promise((_, reject) => {
    abort = () => reject(signal.reason);
    if (signal.aborted) abort();
    else signal.addEventListener("abort", abort, {once: true});
  });
  try {
    return await Promise.race([operation, interruption]);
  } finally {
    signal.removeEventListener("abort", abort);
  }
}

export async function encodeVideo(settings, config, frames, {signal, progress, finalizing}) {
  const failure = new AbortController();
  const muxer = new Mp4(settings);
  const cancel = () => failure.abort(signal.reason);
  const interrupted = failure.signal;
  const encoder = new VideoEncoder({
    output(chunk, metadata) {
      if (interrupted.aborted) return;
      try {
        muxer.append(chunk, metadata);
        progress(muxer.samples.length, muxer.expected);
      } catch (error) {
        failure.abort(error);
      }
    },
    error(error) {
      failure.abort(error);
    },
  });
  signal.addEventListener("abort", cancel, {once: true});
  if (signal.aborted) cancel();
  const {width, height, fps} = settings;
  const inFlight = Math.max(2, Math.min(20, Math.floor(MAX_IN_FLIGHT_BYTES / (width * height * 4))));
  try {
    interrupted.throwIfAborted();
    encoder.configure(config);
    for (let index = 0; index < muxer.expected; index += 1) {
      interrupted.throwIfAborted();
      if (encoder.encodeQueueSize >= 3 || index - muxer.samples.length >= inFlight) {
        // A codec may keep frames after accepting its input queue. Drain it
        // before allocating more frames so even 4K exports have a bounded queue.
        await waitFor(encoder.flush(), interrupted);
      }
      const request = Promise.resolve(frames.nextFrame(index, index / fps));
      let source;
      try {
        source = await waitFor(request, interrupted);
      } catch (error) {
        if (interrupted.aborted) request.then(closeBitmap, () => {});
        throw error;
      }
      const timestamp = frameTimestamp(index, fps);
      try {
        if (source.width !== width || source.height !== height) {
          throw new Error("The recording viewport returned the wrong frame dimensions.");
        }
        const frame = new VideoFrame(source, {timestamp, duration: frameTimestamp(index + 1, fps) - timestamp});
        try {
          encoder.encode(frame, {keyFrame: index % fps === 0});
        } finally {
          frame.close();
        }
      } finally {
        closeBitmap(source);
      }
    }
    finalizing();
    await waitFor(encoder.flush(), interrupted);
    interrupted.throwIfAborted();
    return muxer.finish();
  } finally {
    signal.removeEventListener("abort", cancel);
    if (encoder.state !== "closed") encoder.close();
  }
}

function closeBitmap(source) {
  if (typeof ImageBitmap === "function" && source instanceof ImageBitmap) source.close();
}

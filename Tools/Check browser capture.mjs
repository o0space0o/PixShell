import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {readFile, writeFile} from "node:fs/promises";
import {createServer} from "node:http";
import {extname, resolve, sep} from "node:path";
import {pathToFileURL} from "node:url";

const modulePath = process.env.PIXSHELL_PLAYWRIGHT_MODULE;
const {chromium, firefox, webkit} = await import(modulePath ? pathToFileURL(resolve(modulePath)).href : "playwright");
const engines = {edge: chromium, chromium, firefox, webkit};
const args = process.argv.slice(2);
if (args[0] === "--release" && !args[1]) throw new Error("--release requires a staged release directory.");
const release = args[0] === "--release" ? resolve(args.splice(0, 2)[1]) : null;
const requested = args;
const browsers = requested.length ? requested : Object.keys(engines);
const scripts = new Map(await Promise.all(["Capture.js", "Video encoder.js"].map(async (name) =>
  [`/${encodeURI(name)}`, await readFile(new URL(`../Web/${name}`, import.meta.url))])));

const pageSource = `<!doctype html><meta charset="utf-8"><title>PixShell capture check</title>
<button id="png">PNG</button><button id="mp4">MP4</button><button id="cancel">Cancel</button>
<script type="module">
import {createCapture} from "/Capture.js";
const states = [];
let closed = 0;
let waiting = false;
let releaseFrame;
let fail;
let openingNotice;
let openingControls;
function makeCanvas(width, height) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  return canvas;
}
const capture = createCapture({
  screenshot({controls}) {
    const canvas = makeCanvas(48, 36);
    const paint = canvas.getContext("2d");
    paint.fillStyle = "#102032";
    paint.fillRect(0, 0, canvas.width, canvas.height);
    if (controls) {
      paint.fillStyle = "#fff";
      paint.fillRect(5, 5, 10, 10);
    }
    return canvas;
  },
  async openFrames({width, height, fps, seconds, controls}) {
    openingNotice = states.at(-1)?.notice;
    openingControls = controls;
    const canvas = makeCanvas(width, height);
    const paint = canvas.getContext("2d", {alpha: false});
    let expected = 0;
    return {
      async nextFrame(index, time) {
        if (index !== expected++ || time !== index / fps) throw new Error("Playback was not stepped by the export clock.");
        if (fail && index === 1) {
          waiting = true;
          await new Promise(resolve => { releaseFrame = resolve; });
        }
        paint.fillStyle = index < seconds * fps / 2 ? "#d73638" : "#36d738";
        paint.fillRect(0, 0, width, height);
        if (controls) {
          paint.fillStyle = "white";
          paint.fillRect(5, 5, 60, 36);
        }
        return canvas;
      },
      close() { closed += 1; releaseFrame?.(); },
    };
  },
  update(status) { states.push(status); },
});
const configure = (action, count) => { for (let i = 0; i < count; i++) capture.configure(action); };
configure("resolution", 3);
configure("frame-rate", 2);
configure("duration", 5);
configure("controls", 1);
document.querySelector("#png").onclick = () => { window.result = capture.requestScreenshot(); };
document.querySelector("#mp4").onclick = () => { window.result = capture.requestVideo(); };
document.querySelector("#cancel").onclick = () => capture.cancel();
window.captureTest = {
  status: capture.status, states,
  suspend() { fail = true; },
  read() { return {closed, waiting, openingNotice, openingControls}; },
};
</script>`;

const types = new Map([[".html", "text/html"], [".js", "application/javascript"], [".css", "text/css"], [".wasm", "application/wasm"], [".gz", "application/gzip"]]);
const releaseHeaders = release ? await readFile(resolve(release, "_headers"), "utf8") : "";
const policy = releaseHeaders.match(/^\s*Content-Security-Policy:\s*([^\r\n]+)/m)?.[1];

const server = createServer(async (request, response) => {
  if (release) {
    try {
      const path = decodeURIComponent(new URL(request.url, "http://127.0.0.1").pathname);
      if (path === "/capture-decoder") return response.writeHead(200, {"Content-Type": "text/html"})
        .end("<!doctype html><meta charset=utf-8><title>PixShell capture decoder check</title>");
      const file = resolve(release, path === "/" ? "index.html" : path.slice(1));
      const contentType = types.get(extname(file));
      if (!file.startsWith(`${release}${sep}`) || !contentType) return response.writeHead(404).end();
      response.writeHead(200, {"Content-Type": contentType, ...(policy ? {"Content-Security-Policy": policy} : {})})
        .end(await readFile(file));
    } catch (error) {
      response.writeHead(error.code === "ENOENT" ? 404 : 500).end();
    }
    return;
  }
  if (request.url === "/") response.writeHead(200, {"Content-Type": "text/html"}).end(pageSource);
  else if (scripts.has(request.url)) response.writeHead(200, {"Content-Type": "application/javascript"}).end(scripts.get(request.url));
  else response.writeHead(404).end();
});
await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
const origin = `http://127.0.0.1:${server.address().port}`;

function boxes(bytes, left = 0, right = bytes.length) {
  const found = new Map();
  while (left < right) {
    const size = bytes.readUInt32BE(left);
    assert.ok(size >= 8 && size <= right - left, `Invalid MP4 box at ${left}: ${size}`);
    found.set(bytes.toString("ascii", left + 4, left + 8), [left + 8, left + size]);
    left += size;
  }
  return found;
}

function verifyMp4Table(bytes) {
  const root = boxes(bytes);
  assert.deepEqual([...root.keys()], ["ftyp", "mdat", "moov"]);
  const movie = boxes(bytes, ...root.get("moov"));
  const media = boxes(bytes, ...boxes(bytes, ...movie.get("trak")).get("mdia"));
  const tables = boxes(bytes, ...boxes(bytes, ...media.get("minf")).get("stbl"));
  const head = media.get("mdhd")[0];
  assert.equal(bytes.readUInt32BE(head + 12), 120_000);
  assert.equal(bytes.readUInt32BE(head + 16), 600_000);
  const sizes = tables.get("stsz")[0];
  assert.equal(bytes.readUInt32BE(sizes + 8), 120);
  const sampleBytes = Array.from({length: 120}, (_, i) => bytes.readUInt32BE(sizes + 12 + i * 4));
  const [begin, end] = root.get("mdat");
  assert.equal(sampleBytes.reduce((sum, size) => sum + size, 0), end - begin);
  assert.equal(bytes.readUInt32BE(tables.get("stco")[0] + 8), begin);
}

async function routeClip(page, bytes) {
  await page.route("**/recording.mp4", (route) => {
    const request = route.request().headers().range?.match(/^bytes=(\d+)-(\d*)$/);
    if (!request) return route.fulfill({body: bytes, contentType: "video/mp4"});
    const left = Number(request[1]);
    const end = request[2] ? Number(request[2]) : bytes.length - 1;
    return route.fulfill({status: 206, body: bytes.subarray(left, end + 1), contentType: "video/mp4",
      headers: {"Accept-Ranges": "bytes", "Content-Range": `bytes ${left}-${end}/${bytes.length}`}});
  });
}

async function clipColors(page, bytes) {
  await routeClip(page, bytes);
  return page.evaluate(async () => {
    const clip = document.createElement("video");
    clip.muted = true;
    document.body.append(clip);
    const metadata = new Promise((resolve, reject) => {
      clip.onloadedmetadata = resolve;
      clip.onerror = () => reject(new Error(`Playback could not read the recorded MP4: ${clip.error?.message}`));
    });
    clip.src = "/recording.mp4";
    await metadata;
    const canvas = document.createElement("canvas");
    canvas.width = 720;
    canvas.height = 24;
    const context = canvas.getContext("2d");
    async function read(time) {
      await new Promise((resolve) => { clip.onseeked = resolve; clip.currentTime = time; });
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      context.drawImage(clip, 0, 0);
      return [...context.getImageData(100, 20, 1, 1).data];
    }
    return {duration: clip.duration, width: clip.videoWidth, height: clip.videoHeight,
      first: await read(0.5), last: await read(4.5)};
  });
}

function verifyWithFfprobe(path) {
  if (!process.env.PIXSHELL_FFPROBE) return;
  const result = JSON.parse(execFileSync(process.env.PIXSHELL_FFPROBE, ["-v", "error", "-count_frames",
    "-show_entries", "stream=codec_name,codec_type,width,height,avg_frame_rate,nb_read_frames,duration", "-of", "json", path], {encoding: "utf8"}));
  assert.deepEqual(result.streams, [{codec_name: "h264", codec_type: "video", width: 1280, height: 720,
    avg_frame_rate: "24/1", duration: "5.000000", nb_read_frames: "120"}]);
}

async function checkHighPresets(page, name) {
  for (const [width, height, fps, bitrate] of [[2560, 1440, 60, 72_000_000], [3840, 2160, 30, 96_000_000]]) {
    const outcome = await page.evaluate(async ({width, height, fps, bitrate}) => {
      const {videoConfiguration, encodeVideo} = await import("/Video encoder.js");
      const settings = {width, height, fps, bitrate, seconds: .5};
      let config;
      try { config = await videoConfiguration(settings); }
      catch (error) { return {notice: error.message}; }
      const canvas = document.createElement("canvas");
      canvas.width = width;
      canvas.height = height;
      const context = canvas.getContext("2d", {alpha: false});
      const frames = {
        nextFrame(index) {
          context.fillStyle = "#061321";
          context.fillRect(0, 0, width, height);
          context.fillStyle = "#ead5aa";
          context.fillRect(index * 16, height / 3, 400, 40);
          return canvas;
        },
      };
      const signal = new AbortController().signal;
      const blob = await encodeVideo(settings, config, frames, {signal, progress() {}, finalizing() {}});
      const video = document.createElement("video");
      const url = URL.createObjectURL(blob);
      try {
        await new Promise((resolve, reject) => {
          video.onloadedmetadata = resolve;
          video.onerror = () => reject(new Error(video.error?.message || "The video could not open."));
          video.src = url;
        });
        return {width: video.videoWidth, height: video.videoHeight, duration: video.duration, bytes: blob.size};
      } finally {
        video.removeAttribute("src");
        URL.revokeObjectURL(url);
      }
    }, {width, height, fps, bitrate});
    if (outcome.notice) {
      assert.match(outcome.notice, /cannot encode H.264 MP4/);
      console.log(`${name} · ${outcome.notice}`);
    } else {
      assert.deepEqual([outcome.width, outcome.height, outcome.duration], [width, height, .5]);
      console.log(`${name} · ${width} × ${height}, ${fps} fps MP4 opened at the exact duration (${outcome.bytes} bytes).`);
    }
  }
}

async function screenshot(page) {
  const [file] = await Promise.all([page.waitForEvent("download", {timeout: 30_000}), page.keyboard.press("Control+F8")]);
  assert.equal(file.suggestedFilename(), "PixShell screenshot.png");
  return readFile(await file.path());
}

async function verifyTravelScreenshots(page, heading, clean, included, collapsed) {
  const counts = await page.evaluate(async ({heading, clean, included, collapsed}) => {
    const canvas = document.createElement("canvas");
    const context = canvas.getContext("2d");
    const [left, top, width, height] = [Math.floor(heading.x), Math.floor(heading.y), Math.ceil(heading.width), Math.ceil(heading.height)];
    async function pixels(data) {
      const image = new Image();
      image.src = `data:image/png;base64,${data}`;
      await image.decode();
      canvas.width = image.width;
      canvas.height = image.height;
      context.drawImage(image, 0, 0);
      return context.getImageData(left, top, width, height).data;
    }
    const [plain, full, hidden] = await Promise.all([clean, included, collapsed].map(pixels));
    const mask = [];
    let collapsedVisible = 0;
    for (let index = 0; index < full.length; index += 4) {
      if (full[index] < 170 || full[index] - plain[index] < 65) continue;
      const pixel = index / 4;
      mask.push([left + pixel % width, top + Math.floor(pixel / width)]);
      if (hidden[index] > plain[index] + 45) collapsedVisible += 1;
    }
    return {mask, collapsedVisible};
  }, {heading, clean: clean.toString("base64"), included: included.toString("base64"), collapsed: collapsed.toString("base64")});
  assert.ok(counts.mask.length > 65, `Travel title did not appear in the included screenshot (${counts.mask.length} pixels).`);
  assert.ok(counts.collapsedVisible * 3 < counts.mask.length, "Collapsed controls remained in the screenshot.");
  return counts.mask;
}

async function verifyIntegratedVideo(page, bytes, mask, viewport) {
  await routeClip(page, bytes);
  const result = await page.evaluate(async ({mask, viewport}) => {
    const video = document.createElement("video");
    video.muted = true;
    document.body.append(video);
    const ready = new Promise((resolve, reject) => {
      video.onloadedmetadata = resolve;
      video.onerror = () => reject(new Error(video.error?.message || "The recorded MP4 could not play."));
    });
    video.src = "/recording.mp4";
    await ready;
    const width = video.videoWidth;
    const height = video.videoHeight;
    const scale = Math.min(width / viewport.width, height / viewport.height);
    const left = Math.floor((width - Math.round(viewport.width * scale)) / 2);
    const top = Math.floor((height - Math.round(viewport.height * scale)) / 2);
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const context = canvas.getContext("2d");
    async function read(time) {
      await new Promise((resolve) => { video.onseeked = resolve; video.currentTime = time; });
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      context.drawImage(video, 0, 0);
      return context.getImageData(0, 0, width, height).data;
    }
    const first = await read(0.005);
    const last = await read(4.5);
    const countTitle = (pixels) => mask.filter(([x, y]) => {
      x = left + Math.round(x * scale);
      y = top + Math.round(y * scale);
      for (let dy = -1; dy <= 1; dy += 1) {
        for (let dx = -1; dx <= 1; dx += 1) {
          if (pixels[((y + dy) * width + x + dx) * 4] > 105) return true;
        }
      }
      return false;
    }).length;
    const margin = Array.from(context.getImageData(2, Math.floor(height / 2), 1, 1).data);
    let movingPixels = 0;
    for (let y = height / 3; y < height; y += 2) {
      for (let x = width / 2; x < width - left; x += 2) {
        const index = (y * width + x) * 4;
        if (Math.abs(first[index] - last[index]) > 25) movingPixels += 1;
      }
    }
    return {width, height, duration: video.duration, firstTitle: countTitle(first), lastTitle: countTitle(last), margin, movingPixels};
  }, {mask, viewport});
  assert.deepEqual([result.width, result.height, result.duration], [1280, 720, 5]);
  assert.ok(result.firstTitle > mask.length * .65, `First video frame differs from the original Travel title: ${result.firstTitle}/${mask.length} pixels.`);
  assert.ok(result.lastTitle > mask.length * .65, `Late video frame has lost the starting Travel title: ${result.lastTitle}/${mask.length} pixels.`);
  assert.ok(result.margin.slice(0, 3).every((channel) => channel <= 3), "An aspect-preserving MP4 should have its expected black side margin.");
  assert.ok(result.movingPixels > 25, `Rendered Travel did not advance away from the captured controls (${result.movingPixels} changed pixels).`);
}

async function checkStudioCapture(page, context, viewport, fixture) {
  await page.locator("#open-universe").click();
  await page.locator("#open-studio").click();
  await page.getByRole("heading", {name: "Formation studio", exact: true}).waitFor();
  const ready = () => page.locator("#studio-preview-status").waitFor({state: "hidden", timeout: 45_000});
  await ready();
  await page.locator("#studio-file-input").setInputFiles(fixture);
  await page.locator("#studio-selection").filter({hasText: /Studio capture spiral/i}).waitFor();
  await ready();

  const preview = page.locator("#studio-preview-image");
  const rect = await preview.boundingBox();
  const studioPng = await screenshot(page);
  assert.deepEqual([studioPng.readUInt32BE(16), studioPng.readUInt32BE(20)], [viewport.width, viewport.height]);
  const overlay = await preview.evaluate(async (source, encoded) => {
    const image = new Image();
    image.src = `data:image/png;base64,${encoded}`;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = image.width;
    canvas.height = image.height;
    const copy = canvas.getContext("2d");
    copy.drawImage(image, 0, 0);
    const saved = copy.getImageData(0, 0, canvas.width, canvas.height).data;
    const rect = source.getBoundingClientRect();
    const {width, height} = source;
    const rgba = source.getContext("2d").getImageData(0, 0, width, height).data;
    let transparent = 0;
    let luminous = 0;
    let savedLuminous = 0;
    for (let y = 8; y < height - 8; y += 2) {
      for (let x = 8; x < width - 8; x += 2) {
        const index = (y * width + x) * 4;
        if (rgba[index + 3] === 0) transparent += 1;
        const foreground = rgba[index] * rgba[index + 3] / 255;
        if (foreground > 50) {
          luminous += 1;
          const dx = Math.floor(rect.left + (x + .5) * rect.width / width);
          const dy = Math.floor(rect.top + (y + .5) * rect.height / height);
          if (saved[(dy * canvas.width + dx) * 4] > foreground * .65) savedLuminous += 1;
        }
      }
    }
    return {transparent, luminous, savedLuminous};
  }, studioPng.toString("base64"));
  assert.ok(overlay.transparent > 100 && overlay.luminous > 100, `Studio has no distinct transparent and glowing regions: ${JSON.stringify(overlay)}.`);
  assert.ok(overlay.savedLuminous > overlay.luminous * .85, `The PNG missed the displayed Studio preview: ${JSON.stringify(overlay)}.`);
  if (process.env.PIXSHELL_CAPTURE_STUDIO_OUTPUT) {
    await writeFile(process.env.PIXSHELL_CAPTURE_STUDIO_OUTPUT.replace(/\.mp4$/i, "") + ".png", studioPng);
  }
  console.log("Actual Studio PNG matched the transparent formation preview. Checking captured playback.");

  const download = page.waitForEvent("download", {timeout: 180_000}).catch((error) => error);
  await page.locator("#studio-play").click();
  await page.keyboard.press("Control+F9");
  const file = await download;
  if (file instanceof Error) throw new Error(await page.locator("#capture-notice").textContent(), {cause: file});
  const path = await file.path();
  const bytes = await readFile(path);
  verifyMp4Table(bytes);
  verifyWithFfprobe(path);
  const decoder = await context.newPage();
  await decoder.goto(`${origin}/capture-decoder`);
  await routeClip(decoder, bytes);
  const playback = await decoder.evaluate(async ({rect, viewport}) => {
    const video = document.createElement("video");
    video.muted = true;
    document.body.append(video);
    await new Promise((resolve, reject) => {
      video.onloadedmetadata = resolve;
      video.onerror = () => reject(new Error(video.error?.message || "The Studio video could not open."));
      video.src = "/recording.mp4";
    });
    const width = video.videoWidth;
    const height = video.videoHeight;
    const scale = Math.min(width / viewport.width, height / viewport.height);
    const left = Math.floor((width - Math.round(viewport.width * scale)) / 2);
    const top = Math.floor((height - Math.round(viewport.height * scale)) / 2);
    const x0 = Math.floor(left + rect.x * scale);
    const y0 = Math.floor(top + rect.y * scale);
    const x1 = Math.ceil(x0 + rect.width * scale);
    const y1 = Math.ceil(y0 + rect.height * scale);
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    const paint = canvas.getContext("2d");
    async function read(time) {
      await new Promise((resolve) => { video.onseeked = resolve; video.currentTime = time; });
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      paint.drawImage(video, 0, 0);
      return paint.getImageData(0, 0, width, height).data;
    }
    const start = await read(.05);
    const afterEnd = await read(1.3);
    const last = await read(4.5);
    let faded = 0;
    let late = 0;
    let parked = 0;
    let outside = 0;
    for (let y = 0; y < height; y += 2) {
      for (let x = left; x < width - left; x += 2) {
        const index = (y * width + x) * 4;
        if (x >= x0 + 8 && x < x1 - 8 && y >= y0 + 8 && y < y1 - 8) {
          if (start[index] - afterEnd[index] > 28) faded += 1;
          if (Math.abs(afterEnd[index] - last[index]) > 25) late += 1;
        } else if (x + 12 < x0 || x >= x1 + 12 || y + 12 < y0 || y >= y1 + 12) {
          parked += Math.abs(start[index] - last[index]);
          outside += 1;
        }
      }
    }
    return {faded, late, parked, outside};
  }, {rect, viewport});
  assert.ok(playback.faded > 100, `The Studio preview did not play its authored fade: ${JSON.stringify(playback)}.`);
  assert.ok(playback.late * 4 < playback.faded, `The Studio preview restarted after its authored end: ${JSON.stringify(playback)}.`);
  assert.ok(playback.parked < playback.outside * 2, `The Studio background moved during export: ${JSON.stringify(playback)}.`);
  if (process.env.PIXSHELL_CAPTURE_STUDIO_OUTPUT) await file.saveAs(process.env.PIXSHELL_CAPTURE_STUDIO_OUTPUT);
  console.log("Actual Studio PNG transparency and MP4 playback end verified against the parked sky.");
}

async function checkRelease(browser, name) {
  const viewport = {width: 1152, height: 768};
  const context = await browser.newContext({viewport, acceptDownloads: true, reducedMotion: "reduce"});
  try {
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(origin);
    await page.locator('#pixshell[data-renderer-state="ready"]').waitFor({state: "attached"});
    const openTravel = async () => {
      await page.locator("#open-flight").click();
      await page.getByRole("heading", {name: "Travel", exact: true}).waitFor();
      await page.waitForFunction(() => !document.querySelector("[data-particle-motion]"));
      await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    };
    const openCapture = async () => {
      await page.locator("#open-capture").click();
      await page.getByRole("heading", {name: "Capture", exact: true}).waitFor();
    };
    await openTravel();
    const heading = await page.getByRole("heading", {name: "Travel", exact: true}).boundingBox();
    const clean = await screenshot(page);
    await openCapture();
    const setting = (action) => page.locator(`[data-capture-setting="${action}"]`);
    const value = (action) => page.locator(`[data-capture-value="${action}"]`);
    const select = async (action, label) => {
      for (let index = 0; index < 6; index += 1) {
        if ((await value(action).textContent()).trim() === label) return;
        await setting(action).click();
      }
      assert.equal((await value(action).textContent()).trim(), label);
    };
    await setting("controls").click();
    assert.match(await value("controls").textContent(), /Included|With controls|Current view/);
    await select("resolution", "720p");
    await select("duration", "5 s");
    await select("frame-rate", "24 fps");
    await openTravel();
    const included = await screenshot(page);
    await page.locator("#toggle-controls").click();
    await page.locator('#pixshell[data-controls-hidden="true"]').waitFor({state: "attached"});
    const collapsed = await screenshot(page);
    for (const png of [clean, included, collapsed]) {
      assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [viewport.width, viewport.height]);
    }
    const mask = await verifyTravelScreenshots(page, heading, clean, included, collapsed);
    await page.locator("#toggle-controls").click();
    await page.waitForFunction(() => document.getElementById("pixshell").dataset.controlsHidden !== "true");
    await openTravel();
    const download = page.waitForEvent("download", {timeout: 120_000}).catch((error) => error);
    await page.keyboard.press("Control+F9");
    await openCapture();
    const notice = page.locator("#capture-notice");
    const progressObserved = page.waitForFunction(() => {
      const progress = document.getElementById("capture-progress");
      if (!progress?.getClientRects().length) return false;
      const value = Number(progress.getAttribute("aria-valuenow"));
      return value > 0 && value < 100;
    }, null, {timeout: 30_000}).then(() => true, () => false);
    const result = await Promise.race([
      download,
      notice.filter({hasText: /WebCodecs video encoding|cannot encode H.264 MP4/})
        .waitFor({timeout: 120_000}).then(() => null, (error) => error),
    ]);
    if (result === null) {
      assert.deepEqual(errors, []);
      console.log(`${name} ${browser.version()} · actual Travel PNGs verified. ${await notice.textContent()}`);
      return;
    }
    if (result instanceof Error) throw new Error(await notice.textContent(), {cause: result});
    assert.ok(await progressObserved, "Capture did not expose actual progress while exporting.");
    const file = result;
    assert.equal(file.suggestedFilename(), "PixShell journey.mp4");
    const path = await file.path();
    const bytes = await readFile(path);
    verifyMp4Table(bytes);
    verifyWithFfprobe(path);
    const decoder = await context.newPage();
    await decoder.goto(`${origin}/capture-decoder`);
    await verifyIntegratedVideo(decoder, bytes, mask, viewport);
    if (process.env.PIXSHELL_CAPTURE_DIAGNOSTIC) await file.saveAs(process.env.PIXSHELL_CAPTURE_DIAGNOSTIC);
    await openTravel();
    let cancelledDownloads = 0;
    const countDownload = () => { cancelledDownloads += 1; };
    page.on("download", countDownload);
    await page.keyboard.press("Control+F9");
    await openCapture();
    await page.locator("#cancel-capture").click();
    await notice.filter({hasText: "Capture cancelled."}).waitFor();
    await page.locator("#capture-job").waitFor({state: "hidden"});
    assert.equal(cancelledDownloads, 0);
    page.off("download", countDownload);
    await openTravel();
    assert.equal((await screenshot(page)).readUInt32BE(16), viewport.width);
    if (process.env.PIXSHELL_CAPTURE_STUDIO_FIXTURE) {
      await checkStudioCapture(page, context, viewport, process.env.PIXSHELL_CAPTURE_STUDIO_FIXTURE);
    }
    assert.deepEqual(errors, []);
    console.log(`${name} ${browser.version()} · actual Travel PNG and MP4, opening and collapsed controls, motion, and cancellation verified.`);
  } finally {
    await context.close();
  }
}

try {
  for (const name of browsers) {
    assert.ok(Object.hasOwn(engines, name), `Unknown browser ${name}.`);
    const browser = await engines[name].launch({headless: true, ...(name === "edge" ? {channel: "msedge"} : {})});
    try {
      if (release) {
        await checkRelease(browser, name);
        continue;
      }
      const page = await browser.newPage({viewport: {width: 390, height: 800}, acceptDownloads: true});
      await page.goto(origin);
      await page.waitForFunction(() => window.captureTest);
      const pngDownload = page.waitForEvent("download").catch((error) => error);
      await page.click("#png");
      assert.equal(await page.evaluate(() => window.result), true,
        (await page.evaluate(() => window.captureTest.status())).notice);
      const png = await pngDownload;
      if (png instanceof Error) throw png;
      assert.equal(png.suggestedFilename(), "PixShell screenshot.png");
      const pngBytes = await readFile(await png.path());
      assert.deepEqual(Array.from(pngBytes.subarray(0, 8)), [137, 80, 78, 71, 13, 10, 26, 10]);
      assert.equal(pngBytes.readUInt32BE(16), 48);
      assert.equal(pngBytes.readUInt32BE(20), 36);

      const downloaded = [];
      page.on("download", (download) => downloaded.push(download));
      await page.click("#mp4");
      const success = await page.evaluate(() => window.result);
      const status = await page.evaluate(() => window.captureTest.status());
      assert.equal(status.busy, false);
      if (!success) {
        assert.match(status.notice, /WebCodecs video encoding|cannot encode H.264 MP4/);
        assert.equal(downloaded.length, 0);
        console.log(`${name} ${browser.version()} · PNG verified. ${status.notice}`);
        continue;
      }

      await page.waitForFunction(() => window.captureTest.status().notice.endsWith("download requested."));
      if (!downloaded.length) await page.waitForEvent("download");
      assert.equal(downloaded.length, 1);
      assert.equal(downloaded[0].suggestedFilename(), "PixShell journey.mp4");
      const path = await downloaded[0].path();
      if (process.env.PIXSHELL_CAPTURE_DIAGNOSTIC) await downloaded[0].saveAs(process.env.PIXSHELL_CAPTURE_DIAGNOSTIC);
      const bytes = await readFile(path);
      verifyMp4Table(bytes);
      verifyWithFfprobe(path);
      const video = await clipColors(page, bytes);
      assert.deepEqual([video.width, video.height, video.duration], [1280, 720, 5]);
      assert.ok(video.first[0] > video.first[1] + 60 && video.last[1] > video.last[0] + 60, JSON.stringify(video));
      const trace = await page.evaluate(() => ({
        ...window.captureTest.read(),
        progress: window.captureTest.states.filter(({progress}) => progress !== null).map(({progress}) => progress),
      }));
      assert.equal(trace.closed, 1);
      assert.equal(trace.openingControls, true);
      assert.doesNotMatch(trace.openingNotice, /Generating/);
      assert.equal(trace.progress[0], 0);
      assert.equal(trace.progress.at(-1), 1);
      assert.ok(trace.progress.some((progress) => progress > 0 && progress < 1));
      assert.deepEqual(trace.progress, [...trace.progress].sort((a, b) => a - b));

      await page.evaluate(() => window.captureTest.suspend());
      await page.click("#mp4");
      await page.waitForFunction(() => window.captureTest.read().waiting);
      await page.click("#cancel");
      assert.equal(await page.evaluate(() => window.result), false);
      assert.equal(await page.evaluate(() => window.captureTest.status().notice), "Capture cancelled.");
      assert.equal(await page.evaluate(() => window.captureTest.read().closed), 2);
      assert.equal(downloaded.length, 1, "A cancelled recording must not trigger a download.");
      console.log(`${name} ${browser.version()} · PNG, five-second H.264 MP4, playback, progress, and cancellation verified.`);
      if (process.env.PIXSHELL_CAPTURE_UHD) await checkHighPresets(page, name);
    } finally {
      await browser.close();
    }
  }
} finally {
  server.close();
}

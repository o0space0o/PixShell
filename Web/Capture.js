import {encodeVideo, hasVideoEncoder, videoConfiguration} from "./Video encoder.js";

const RESOLUTIONS = [[1280, 720, "720p"], [1920, 1080, "1080p"], [2560, 1440, "1440p"], [3840, 2160, "4K UHD"]];
const FRAME_RATES = [24, 30, 60];
const DURATIONS = [5, 10, 15, 30, 60, 120];
const QUALITIES = [["Standard", 8_000_000], ["High", 14_000_000], ["Maximum", 24_000_000]];

function download(blob, filename) {
  const link = document.createElement("a");
  if (!("download" in link) || typeof URL.createObjectURL !== "function") {
    throw new Error("This browser does not support local file downloads.");
  }
  const url = URL.createObjectURL(blob);
  try {
    link.href = url;
    link.download = filename;
    link.hidden = true;
    document.body.append(link);
    link.click();
  } finally {
    link.remove();
    // Let the browser open its download before releasing the Blob URL.
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
  }
}

function png(canvas) {
  if (!canvas || canvas.width === 0 || canvas.height === 0) {
    throw new Error("There is no rendered viewport to capture.");
  }
  if (typeof canvas.convertToBlob === "function") return canvas.convertToBlob({type: "image/png"});
  if (typeof canvas.toBlob !== "function") throw new Error("This browser could not create a PNG.");
  return new Promise((resolve, reject) => canvas.toBlob((blob) => {
    if (blob) resolve(blob);
    else reject(new Error("This browser could not create a PNG."));
  }, "image/png"));
}

export function createCapture({openFrames, screenshot, save = download, update = () => {}}) {
  let resolution = 1;
  let frameRate = 1;
  let duration = 1;
  let quality = 1;
  let controls = false;
  let notice = "";
  let active;

  function settings() {
    const [width, height] = RESOLUTIONS[resolution];
    const fps = FRAME_RATES[frameRate];
    const bitrate = Math.floor(QUALITIES[quality][1] * width * height * fps / (1920 * 1080 * 30));
    return {width, height, fps, seconds: DURATIONS[duration], controls,
      bitrate: Math.max(2_000_000, Math.min(96_000_000, bitrate))};
  }

  function status() {
    const selected = settings();
    return {
      resolutionLabel: RESOLUTIONS[resolution][2],
      frameRateLabel: `${selected.fps} fps`,
      durationLabel: `${selected.seconds} s`,
      qualityLabel: QUALITIES[quality][0],
      controls,
      progress: active?.total ? active.complete / active.total : null,
      busy: Boolean(active),
      videoAvailable: hasVideoEncoder(),
      notice,
    };
  }

  function report() { update(status()); }

  function rateCount() { return resolution === RESOLUTIONS.length - 1 ? 2 : FRAME_RATES.length; }

  function configure(action) {
    if (active) return;
    switch (action) {
      case "resolution":
        resolution = (resolution + 1) % RESOLUTIONS.length;
        frameRate = Math.min(frameRate, rateCount() - 1);
        break;
      case "frame-rate": frameRate = (frameRate + 1) % rateCount(); break;
      case "duration": duration = (duration + 1) % DURATIONS.length; break;
      case "quality": quality = (quality + 1) % QUALITIES.length; break;
      case "controls": controls = !controls; break;
      default: throw new Error(`Unknown capture setting ${action}.`);
    }
    report();
  }

  async function complete(task, work, filename) {
    try {
      const blob = await work;
      task.controller.signal.throwIfAborted();
      task.publishing = true;
      await save(blob, filename);
      notice = `${filename} download requested.`;
      return true;
    } catch (error) {
      notice = task.controller.signal.aborted ? "Capture cancelled."
        : error instanceof Error ? error.message : "The capture could not be completed.";
      return false;
    } finally {
      active = undefined;
      report();
    }
  }

  function start(total, working, filename, operation) {
    if (active) return Promise.resolve(false);
    const task = {controller: new AbortController(), total, complete: 0, percent: 0, publishing: false};
    active = task;
    let work;
    // The frame supplier can copy the opening particles before the Capture
    // status and progress controls are drawn in the live application.
    try { work = operation(task); }
    catch (error) { work = Promise.reject(error); }
    notice = working;
    report();
    return complete(task, work, filename);
  }

  function requestScreenshot() {
    const {controls} = settings();
    return start(0, "Saving PNG…", "PixShell screenshot.png", async (task) => {
      const signal = task.controller.signal;
      const canvas = await screenshot({controls, signal});
      signal.throwIfAborted();
      return png(canvas);
    });
  }

  function requestVideo() {
    const options = settings();
    return start(options.fps * options.seconds, "Generating MP4…", "PixShell journey.mp4", async (task) => {
      const signal = task.controller.signal;
      if (!hasVideoEncoder()) await videoConfiguration(options);
      const frames = await openFrames({...options, signal});
      try {
        signal.throwIfAborted();
        const config = await videoConfiguration(options);
        return await encodeVideo(options, config, frames, {
          signal,
          progress(complete, total) {
            task.complete = complete;
            const percent = Math.floor(100 * complete / total);
            if (percent !== task.percent && !signal.aborted) {
              task.percent = percent;
              report();
            }
          },
          finalizing() {
            if (!signal.aborted) {
              notice = "Finalizing MP4…";
              report();
            }
          },
        });
      } finally {
        await frames.close();
      }
    });
  }

  function cancel() {
    if (!active || active.publishing || active.controller.signal.aborted) return;
    notice = "Cancelling export…";
    active.controller.abort();
    report();
  }

  return {configure, requestScreenshot, requestVideo, cancel, status};
}

export function createCaptureView({viewport, request, captureOverlay, studioView}) {
  function readView(controls) {
    const bounds = viewport.getBoundingClientRect();
    const studio = studioView();
    const rect = studio?.canvas?.getBoundingClientRect();
    const panel = studio?.canvas?.closest(".panel")?.getBoundingClientRect();
    const preview = rect?.width && rect.height ? {
      canvas: studio.canvas,
      recipe: studio.settings.recipe,
      view: studio.settings.view,
      time: studio.settings.time,
      playing: studio.settings.playing,
      duration: studio.settings.duration,
      parked: studio.settings.parked !== false,
      rect: {x: rect.left - bounds.left, y: rect.top - bounds.top, width: rect.width, height: rect.height},
      clip: panel && {left: panel.left - bounds.left, top: panel.top - bounds.top,
        right: panel.right - bounds.left, bottom: panel.bottom - bounds.top},
    } : undefined;
    return {
      width: bounds.width, height: bounds.height, preview, pending: studio?.pending,
      overlay: controls ? captureOverlay() : undefined,
    };
  }

  async function screenshot({controls, signal}) {
    const view = readView(controls);
    const density = window.devicePixelRatio || 1;
    const width = Math.round(view.width * density);
    const height = Math.round(view.height * density);
    const compositor = composeFrames(width, height, view, true);
    const still = view.preview && copyCanvas(view.preview.canvas);
    const space = await request("screenshot", {}, [], signal);
    compositor.paint(space, still);
    return compositor.canvas;
  }

  async function openFrames({width, height, fps, controls, signal}) {
    const view = readView(controls);
    if (view.pending) throw new Error("Wait for the Formation studio preview to finish preparing.");
    const compositor = composeFrames(width, height, view, controls || Boolean(view.preview));
    const preview = view.preview;
    const still = preview && !preview.playing && copyCanvas(preview.canvas);
    const parked = preview?.parked === true;
    const close = () => parked ? undefined : request("capture-end");
    let backdrop;
    let previewTime;
    let previewFrame;
    try {
      if (parked) backdrop = await request("screenshot", {}, [], signal);
      else await request("capture-begin", compositor.renderSize, [], signal);
    } catch (error) {
      if (!parked && signal.aborted) await close().catch(() => {});
      throw error;
    }
    return {
      async nextFrame(index, elapsed) {
        const space = backdrop ?? await request("capture-step", {seconds: index ? 1 / fps : 0}, [], signal);
        let formation = still;
        if (preview?.playing) {
          const time = preview.duration > 0 ? Math.min(preview.duration, preview.time + elapsed) : preview.time + elapsed;
          if (previewTime !== time) {
            previewFrame = await request("preview", {
              recipe: preview.recipe, view: preview.view, time, ...compositor.previewSize,
            }, [], signal);
            previewTime = time;
          }
          formation = previewFrame;
        }
        compositor.paint(space, formation);
        return compositor.canvas;
      },
      close,
    };
  }

  return {screenshot, openFrames};
}

function newCanvas(width, height, alpha) {
  if (!width || !height || width * height > 3840 * 2160 * 4) {
    throw new Error("This capture size exceeds the limit of 33,177,600 pixels.");
  }
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d", {alpha});
  if (!context) throw new Error("The browser could not allocate the capture surface.");
  return {canvas, context};
}

function copyCanvas(source) {
  const {canvas, context} = newCanvas(source.width, source.height, true);
  context.drawImage(source, 0, 0);
  return canvas;
}

function createFrameSurface(alpha) {
  const {canvas, context} = newCanvas(1, 1, alpha);
  let uploaded;
  return (frame) => {
    if (frame === uploaded) return canvas;
    const {width, height, buffer} = frame;
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    context.putImageData(new ImageData(new Uint8ClampedArray(buffer), width, height), 0, 0);
    uploaded = frame;
    return canvas;
  };
}

function composeFrames(width, height, view, preserve) {
  const {canvas, context} = newCanvas(width, height, false);
  const scale = Math.min(width / view.width, height / view.height);
  const renderWidth = preserve ? Math.max(1, Math.round(view.width * scale)) : width;
  const renderHeight = preserve ? Math.max(1, Math.round(view.height * scale)) : height;
  const x = Math.floor((width - renderWidth) / 2);
  const y = Math.floor((height - renderHeight) / 2);
  const source = createFrameSurface(false);
  const previewSurface = view.preview && createFrameSurface(true);
  const area = view.preview?.rect;
  const clip = view.preview?.clip;
  const previewSize = area && {width: Math.max(1, Math.round(area.width * scale)), height: Math.max(1, Math.round(area.height * scale))};
  context.imageSmoothingQuality = "high";
  return {
    canvas, renderSize: {width: renderWidth, height: renderHeight}, previewSize,
    paint(space, preview) {
      context.fillStyle = "#000";
      context.fillRect(0, 0, width, height);
      context.drawImage(source(space), x, y, renderWidth, renderHeight);
      if (area && preview) {
        context.save();
        context.beginPath();
        context.rect(x, y, renderWidth, renderHeight);
        context.clip();
        if (clip) {
          context.beginPath();
          context.rect(x + clip.left * scale, y + clip.top * scale,
            (clip.right - clip.left) * scale, (clip.bottom - clip.top) * scale);
          context.clip();
        }
        const drawing = preview instanceof HTMLCanvasElement ? preview : previewSurface(preview);
        context.drawImage(drawing, x + area.x * scale, y + area.y * scale, area.width * scale, area.height * scale);
        context.restore();
      }
      if (view.overlay) context.drawImage(view.overlay, x, y, renderWidth, renderHeight);
    },
  };
}

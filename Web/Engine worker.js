let engine;
let canvas;
let context;
let width = 0;
let height = 0;
let image;
let pixelAddress = -1;
let frameBuffer;
let frameRequest;
let lastFrame;
let elapsed = 0;
let firstPaint = true;
let visible = true;
let failed = false;
let previousJourney;
let previousGear;
let presentedWidth;
let presentedHeight;

const DRAW_ERROR = "The universe stopped rendering.";

function resize(nextWidth, nextHeight) {
  if (width === nextWidth && height === nextHeight) return;
  if (engine.pixshell_resize(nextWidth, nextHeight) !== 1) {
    throw new Error("The requested render size is unavailable.");
  }
  width = nextWidth;
  height = nextHeight;
  canvas.width = width;
  canvas.height = height;
  image = undefined;
}

function reportControls() {
  const journey = engine.pixshell_journey_active() === 1;
  const gear = engine.pixshell_speed_gear();
  if (journey !== previousJourney || gear !== previousGear) {
    previousJourney = journey;
    previousGear = gear;
    postMessage({type: "controls", journey, gear});
  }
}

function fail(error) {
  failed = true;
  stopDrawing();
  postMessage({type: "error", message: error instanceof Error ? error.message : DRAW_ERROR});
}

function stopDrawing() {
  if (frameRequest !== undefined) cancelAnimationFrame(frameRequest);
  frameRequest = undefined;
  lastFrame = undefined;
}

function scheduleDrawing() {
  if (engine && visible && !failed && frameRequest === undefined) {
    frameRequest = requestAnimationFrame(draw);
  }
}

function draw(time) {
  frameRequest = undefined;
  const seconds = lastFrame === undefined ? 0 : Math.min(1, Math.max(0, (time - lastFrame) / 1000));
  elapsed += seconds;
  lastFrame = time;
  try {
    if (engine.pixshell_draw(seconds, elapsed) !== 1) throw new Error(DRAW_ERROR);
    // Draw and resize can grow WebAssembly memory and detach older views.
    const newAddress = engine.pixshell_pixels() >>> 0;
    const newBuffer = engine.memory.buffer;
    if (!image || pixelAddress !== newAddress || frameBuffer !== newBuffer) {
      pixelAddress = newAddress;
      frameBuffer = newBuffer;
      const pixels = new Uint8ClampedArray(frameBuffer, pixelAddress, width * height * 4);
      image = new ImageData(pixels, width, height);
    }
    context.putImageData(image, 0, 0);
    if (width !== presentedWidth || height !== presentedHeight) {
      presentedWidth = width;
      presentedHeight = height;
      postMessage({type: "size", width, height});
    }
    if (firstPaint) {
      firstPaint = false;
      postMessage({type: "ready"});
    }
    reportControls();
    scheduleDrawing();
  } catch (error) {
    fail(error);
  }
}

async function initialize(message) {
  if (typeof requestAnimationFrame !== "function") {
    throw new Error("This browser does not support worker animation. Use a current browser.");
  }
  canvas = message.canvas;
  visible = message.visible;
  context = canvas.getContext("2d", {alpha: false});
  if (!context) throw new Error("The browser could not create the space viewport.");
  const response = await fetch(new URL("./pixshell_web.wasm", import.meta.url));
  if (!response.ok) throw new Error("The PixShell engine file could not be loaded.");
  const {instance} = await WebAssembly.instantiateStreaming(response, {});
  const loaded = instance.exports;
  const seed = crypto.getRandomValues(new Uint32Array(2));
  if (loaded.pixshell_init(seed[0], seed[1]) !== 1) {
    throw new Error("The browser did not initialize the universe.");
  }
  if (message.reducedMotion && loaded.pixshell_journey_active() === 1) {
    loaded.pixshell_command(0);
  }
  engine = loaded;
  resize(message.width, message.height);
  reportControls();
  scheduleDrawing();
}

addEventListener("message", async ({data}) => {
  if (failed) return;
  try {
    if (data.type === "initialize") {
      await initialize(data);
    } else if (data.type === "visibility") {
      visible = data.visible;
      if (visible) scheduleDrawing();
      else stopDrawing();
    } else if (engine) {
      switch (data.type) {
        case "resize":
          resize(data.width, data.height);
          break;
        case "look":
          engine.pixshell_look(data.yaw, data.pitch);
          break;
        case "key":
          engine.pixshell_key(data.action, data.pressed ? 1 : 0);
          break;
        case "command":
          engine.pixshell_command(data.command);
          reportControls();
          break;
      }
    }
  } catch (error) {
    fail(error);
  }
});

let engine;
let canvas;
let context;
let width = 0;
let height = 0;
let image;
let pixelAddress = -1;
let frameBuffer;
let elapsed = 0;
let failed = false;
let previousJourney;
let previousGear;
let presentedWidth;
let presentedHeight;

const DRAW_ERROR = "The universe stopped rendering.";

function resize(nextWidth, nextHeight) {
  if (width === nextWidth && height === nextHeight) return true;
  if (engine.pixshell_resize(nextWidth, nextHeight) !== 1) return false;
  width = nextWidth;
  height = nextHeight;
  image = undefined;
  return true;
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

function draw({seconds, width: nextWidth, height: nextHeight, buffer}) {
  const changingSize = nextWidth !== presentedWidth || nextHeight !== presentedHeight;
  function rejectSize() {
    if (presentedWidth === undefined) throw new Error("The requested render size is unavailable.");
    postMessage({type: "size-rejected", width: nextWidth, height: nextHeight});
  }
  if (!resize(nextWidth, nextHeight)) {
    rejectSize();
    return;
  }
  elapsed += seconds;
  if (engine.pixshell_draw(seconds, elapsed) !== 1) {
    if (!changingSize) throw new Error(DRAW_ERROR);
    rejectSize();
    return;
  }
  // Drawing can grow WebAssembly memory and detach older views.
  const newAddress = engine.pixshell_pixels() >>> 0;
  const newBuffer = engine.memory.buffer;
  const length = width * height * 4;
  const frame = {type: "frame", width, height};
  if (context) {
    if (!image || pixelAddress !== newAddress || frameBuffer !== newBuffer) {
      pixelAddress = newAddress;
      frameBuffer = newBuffer;
      image = new ImageData(new Uint8ClampedArray(frameBuffer, pixelAddress, length), width, height);
    }
    // Keep the previous frame until the replacement pixels are ready.
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    context.putImageData(image, 0, 0);
    postMessage(frame);
  } else {
    const output = buffer?.byteLength === length ? buffer : new ArrayBuffer(length);
    new Uint8ClampedArray(output).set(new Uint8ClampedArray(newBuffer, newAddress, length));
    postMessage({...frame, buffer: output}, [output]);
  }
  presentedWidth = width;
  presentedHeight = height;
  reportControls();
}

async function initialize(message) {
  canvas = message.canvas;
  if (canvas) {
    context = canvas.getContext("2d", {alpha: false});
    if (!context) {
      failed = true;
      postMessage({type: "error", message: "This browser could not create the worker canvas.", allowStandard: true});
      return;
    }
  }
  const response = await fetch(new URL("./pixshell_web.wasm", import.meta.url));
  if (!response.ok) throw new Error("The PixShell engine file could not be loaded.");
  const {instance} = await WebAssembly.instantiate(await response.arrayBuffer(), {});
  const loaded = instance.exports;
  const seed = crypto.getRandomValues(new Uint32Array(2));
  if (loaded.pixshell_init(seed[0], seed[1]) !== 1) {
    throw new Error("The browser did not initialize the universe.");
  }
  if (message.reducedMotion && loaded.pixshell_journey_active() === 1) {
    loaded.pixshell_command(0);
  }
  engine = loaded;
  reportControls();
  postMessage({type: "initialized"});
}

addEventListener("message", async ({data}) => {
  if (failed) return;
  try {
    if (data.type === "initialize") {
      await initialize(data);
    } else if (engine) {
      switch (data.type) {
        case "draw":
          draw(data);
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
    failed = true;
    postMessage({type: "error", message: error instanceof Error ? error.message : DRAW_ERROR});
  }
});

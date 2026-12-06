let engine;
let canvas;
let context;
let width = 0;
let height = 0;
let image;
let pixelAddress = -1;
let frameBuffer;
let failed = false;
let previousControls;
let presentedWidth;
let presentedHeight;

const DRAW_ERROR = "The universe stopped rendering.";
const requests = new Map([
  ["presets", 0], ["validate", 1], ["validate-recipe", 2], ["variants", 3],
  ["preview", 4], ["use-field", 5], ["built-in-field", 6], ["new-universe", 6],
  ["capture-begin", 7], ["capture-step", 8], ["capture-end", 9], ["author", 10],
  ["place", 12], ["clear-placement", 13],
]);
const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

function currentSeed() {
  const [low, high] = crypto.getRandomValues(new Uint32Array(2));
  const salt = BigInt(Date.now()) ^ (BigInt(high) << 32n) ^ BigInt(low);
  return salt.toString(16).padStart(16, "0");
}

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
  const route = engine.pixshell_route();
  const angle = engine.pixshell_angle();
  const seed = [engine.pixshell_seed_high(), engine.pixshell_seed_low()]
    .map(word => (word >>> 0).toString(16).padStart(8, "0")).join("");
  const controls = {journey, gear, route, angle, seed};
  if (!previousControls || Object.keys(controls).some(key => controls[key] !== previousControls[key])) {
    previousControls = controls;
    const labels = engineRequest(11, null);
    postMessage({type: "controls", ...controls, ...labels});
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
  if (engine.pixshell_draw(seconds) !== 1) {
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
  const seed = currentSeed();
  if (loaded.pixshell_init(parseInt(seed.slice(8), 16), parseInt(seed.slice(0, 8), 16)) !== 1) {
    throw new Error("The browser did not initialize the universe.");
  }
  if (message.reducedMotion && loaded.pixshell_journey_active() === 1) {
    loaded.pixshell_command(0);
  }
  engine = loaded;
  reportControls();
  postMessage({type: "initialized"});
}

function studioRequest({id, command, payload}) {
  try {
    if (command === "park") {
      engine.pixshell_park(payload?.parked ? 1 : 0);
      postMessage({type: "studio-result", id, result: null});
      return;
    }
    if (command === "screenshot") {
      if (presentedWidth === undefined) throw new Error("Wait for the first universe frame.");
      const buffer = copyPixels(engine.pixshell_pixels(), presentedWidth, presentedHeight);
      postMessage({
        type: "studio-result", id,
        result: {width: presentedWidth, height: presentedHeight, buffer},
      }, [buffer]);
      return;
    }
    const operation = requests.get(command);
    if (operation === undefined) throw new Error("The requested Studio command is unsupported.");
    if (command === "use-field" || command === "built-in-field" || command === "new-universe") {
      payload = {...payload, seed: payload?.seed ?? currentSeed()};
    }
    const result = engineRequest(operation, payload);
    const transfers = [];
    if (command === "preview" || command === "capture-step") {
      const pixels = command === "preview" ? engine.pixshell_studio_pixels() : engine.pixshell_capture_pixels();
      result.buffer = copyPixels(pixels, result.width, result.height);
      transfers.push(result.buffer);
    }
    postMessage({type: "studio-result", id, result}, transfers);
    reportControls();
  } catch (error) {
    postMessage({type: "studio-result", id, error: error instanceof Error ? error.message : "The Studio request did not complete."});
  }
}

function engineRequest(operation, payload) {
  const bytes = textEncoder.encode(JSON.stringify(payload ?? null));
  const address = engine.pixshell_request_buffer(bytes.length) >>> 0;
  if (!address) throw new Error("The Studio request exceeds the available memory.");
  new Uint8Array(engine.memory.buffer, address, bytes.length).set(bytes);
  const ok = engine.pixshell_request(operation) === 1;
  const raw = new Uint8Array(
    engine.memory.buffer,
    engine.pixshell_reply() >>> 0,
    engine.pixshell_reply_length() >>> 0,
  );
  const result = JSON.parse(textDecoder.decode(raw));
  if (!ok) throw new Error(result);
  return result;
}

function copyPixels(address, width, height) {
  return new Uint8Array(engine.memory.buffer, address >>> 0, width * height * 4).slice().buffer;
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
        case "travel-profile":
          if (data.profile === "route" || data.profile === "angle") {
            engine.pixshell_travel_profile(data.profile === "route" ? 0 : 1, data.index);
            reportControls();
          }
          break;
        case "park":
          engine.pixshell_park(data.active ? 1 : 0);
          break;
        case "studio":
          studioRequest(data);
          break;
      }
    }
  } catch (error) {
    failed = true;
    postMessage({type: "error", message: error instanceof Error ? error.message : DRAW_ERROR});
  }
});

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";

const wasmPath = process.argv[2] ?? new URL(
    "./target/wasm32-unknown-unknown/release/pixshell_web.wasm",
    import.meta.url,
);
const { module, instance } = await WebAssembly.instantiate(await readFile(wasmPath));
assert.deepEqual(WebAssembly.Module.imports(module), []);
const engine = instance.exports;
const width = 320;
const height = 180;

function frame(seconds, elapsed, sampleWidth = width, sampleHeight = height) {
    assert.equal(engine.pixshell_draw(seconds, elapsed), 1);
    return new Uint8Array(
        engine.memory.buffer,
        engine.pixshell_pixels(),
        sampleWidth * sampleHeight * 4,
    );
}

function digest(buffer) {
    return createHash("sha256").update(buffer).digest("hex");
}

function studio(command, payload) {
    const bytes = new TextEncoder().encode(JSON.stringify(payload ?? null));
    const address = engine.pixshell_request_buffer(bytes.length) >>> 0;
    assert.ok(address);
    new Uint8Array(engine.memory.buffer, address, bytes.length).set(bytes);
    const status = engine.pixshell_request(command);
    const answer = new Uint8Array(
        engine.memory.buffer,
        engine.pixshell_reply() >>> 0,
        engine.pixshell_reply_length() >>> 0,
    );
    const result = JSON.parse(new TextDecoder().decode(answer));
    assert.equal(status, 1, String(result));
    return result;
}

assert.equal(engine.pixshell_pixels(), 0);
assert.equal(engine.pixshell_init(37, 4), 1);
assert.equal(engine.pixshell_journey_active(), 1);
assert.equal(engine.pixshell_speed_gear(), 5);
assert.equal(engine.pixshell_resize(width, height), 1);
assert.equal(engine.pixshell_resize(0, 100), 0);
assert.equal(engine.pixshell_resize(5120, 5120), 0);
assert.equal(engine.pixshell_resize(5121, 1080), 0);
assert.equal(engine.pixshell_resize(0xffffffff, 720), 0);
assert.equal(engine.pixshell_draw(Number.NaN, 0), 0);
assert.equal(engine.pixshell_draw(1.1, 0), 0);

let filled = 0;
let dark = 0;
const launch = frame(0, 0);
for (let offset = 0; offset < launch.length; offset += 4) {
    assert.equal(launch[offset + 3], 255);
    const peak = Math.max(launch[offset], launch[offset + 1], launch[offset + 2]);
    if (peak > 0) {
        filled += 1;
    }
    if (peak < 20) {
        dark += 1;
    }
}
assert.ok(filled > 1000, filled + " visibly lit pixels at launch");
assert.ok(dark > width * height / 2, "deep field should have a dark background");
const launchDigest = digest(launch);

engine.pixshell_command(2);
assert.equal(engine.pixshell_speed_gear(), 6);
for (let step = 0; step < 4; step += 1) engine.pixshell_command(2);
assert.equal(engine.pixshell_speed_gear(), 8);
for (let step = 0; step < 3; step += 1) engine.pixshell_command(1);
assert.equal(engine.pixshell_speed_gear(), 5);
engine.pixshell_key(4, 1);
engine.pixshell_key(4, 0);
frame(1 / 60, 1 / 60);
assert.equal(engine.pixshell_journey_active(), 0);
engine.pixshell_look(0.30, -0.15);
assert.notEqual(digest(frame(0.04, 0)), launchDigest);
engine.pixshell_command(3);
assert.equal(engine.pixshell_journey_active(), 0);
assert.equal(digest(frame(0, 0)), launchDigest);

engine.pixshell_init(37, 4);
engine.pixshell_resize(width, height);
const delayedFrame = digest(frame(0.25, 0.25));
engine.pixshell_init(37, 4);
engine.pixshell_resize(width, height);
for (let step = 1; step < 30; step += 1) {
    frame(1 / 120, step / 120);
}
assert.equal(digest(frame(1 / 120, 0.25)), delayedFrame);

assert.equal(engine.pixshell_init(37, 5), 1);
assert.equal(engine.pixshell_resize(width, height), 1);
assert.notEqual(digest(frame(0, 0)), launchDigest);

engine.pixshell_travel_profile(0, 3);
engine.pixshell_travel_profile(1, 2);
assert.match(studio(11).routeLabel, /Diagonal/);
assert.match(studio(11).angleLabel, /Right/);
const originalFrame = digest(frame(0, 0));
studio(7, {width, height});
studio(8, {seconds: 0.1});
const capture = new Uint8Array(engine.memory.buffer, engine.pixshell_capture_pixels() >>> 0, width * height * 4);
assert.notEqual(digest(capture), originalFrame);
assert.equal(digest(frame(0, 0)), originalFrame);
studio(9);

const library = studio(0);
const recipe = library.formations[0];
const preview = studio(4, {recipe, time: 0, width, height});
assert.equal(preview.spatialSamples, 96);
const previewPixels = new Uint8Array(engine.memory.buffer, engine.pixshell_studio_pixels() >>> 0, width * height * 4);
assert.equal(previewPixels[3], 0);
assert.ok(previewPixels.some((byte, index) => index % 4 === 3 && byte > 0));
studio(12, {recipe});
assert.equal(engine.pixshell_journey_active(), 0);
assert.notEqual(digest(frame(0, 0)), originalFrame);
studio(13);
assert.equal(digest(frame(0, 0)), originalFrame);

console.log("Engine checks passed. %d lit pixels at 320 × 180.", filled);
for (const [sampleWidth, sampleHeight] of [[960, 540], [1920, 1080], [3840, 2160], [5120, 1440]]) {
    const samples = [];
    assert.equal(engine.pixshell_resize(sampleWidth, sampleHeight), 1);
    const pixels = frame(0, 0, sampleWidth, sampleHeight);
    assert.equal(pixels.length, sampleWidth * sampleHeight * 4);
    assert.equal(pixels.at(-1), 255);
    for (let i = 1; i <= 12; i += 1) {
        const start = performance.now();
        frame(1 / 60, i / 60, sampleWidth, sampleHeight);
        samples.push(performance.now() - start);
    }
    samples.sort((a, b) => a - b);
    console.log("%d × %d sample median %s ms, %s MiB of Wasm memory.",
        sampleWidth, sampleHeight, samples[6].toFixed(1), (engine.memory.buffer.byteLength / 1048576).toFixed(1));
}

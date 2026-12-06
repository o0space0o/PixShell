const limit = 64 * 1024 * 1024;
const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", {fatal: true});
const dataHeaders = [0x04034b50, 0x02014b50, 0x06054b50];
const crcTable = Uint32Array.from({length: 256}, (_, index) => {
  for (let bit = 0; bit < 8; bit += 1) index = (index >>> 1) ^ (index & 1 ? 0xedb88320 : 0);
  return index;
});

function checksum(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) crc = (crc >>> 8) ^ crcTable[(crc ^ byte) & 255];
  return (crc ^ 0xffffffff) >>> 0;
}

function storedZip(entries) {
  const contents = [];
  const directory = [];
  let offset = 0;
  let directorySize = 0;
  for (const [filename, bytes] of entries) {
    const name = encoder.encode(filename);
    const local = new DataView(new ArrayBuffer(30));
    const central = new DataView(new ArrayBuffer(46));
    const crc = checksum(bytes);
    local.setUint32(0, dataHeaders[0], true);
    central.setUint32(0, dataHeaders[1], true);
    central.setUint16(4, 20, true);
    for (const [header, start] of [[local, 4], [central, 6]]) {
      header.setUint16(start, 20, true);
      header.setUint16(start + 8, 33, true);
      header.setUint32(start + 10, crc, true);
      header.setUint32(start + 14, bytes.length, true);
      header.setUint32(start + 18, bytes.length, true);
      header.setUint16(start + 22, name.length, true);
    }
    central.setUint32(42, offset, true);
    contents.push(local.buffer, name, bytes);
    directory.push(central.buffer, name);
    offset += local.byteLength + name.length + bytes.length;
    directorySize += central.byteLength + name.length;
  }
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, dataHeaders[2], true);
  end.setUint16(8, entries.length, true);
  end.setUint16(10, entries.length, true);
  end.setUint32(12, directorySize, true);
  end.setUint32(16, offset, true);
  return new Blob([...contents, ...directory, end.buffer], {type: "application/zip"});
}

function readStudioArchive(buffer) {
  const header = new DataView(buffer);
  let offset = 0;
  let entries = 0;
  const values = new Map();
  while (offset + 30 <= header.byteLength && header.getUint32(offset, true) === dataHeaders[0]) {
    if (++entries > 16) throw new Error("The baseline archive has too many entries.");
    const flags = header.getUint16(offset + 6, true);
    const codec = header.getUint16(offset + 8, true);
    const length = header.getUint32(offset + 18, true);
    const uncompressed = header.getUint32(offset + 22, true);
    const nameLength = header.getUint16(offset + 26, true);
    const nameStart = offset + 30;
    const dataStart = nameStart + nameLength + header.getUint16(offset + 28, true);
    if (flags !== 0 || codec !== 0 || length !== uncompressed || dataStart + length > header.byteLength) {
      throw new Error("Open a PixShell baseline archive or import the extracted files.");
    }
    const name = decoder.decode(new Uint8Array(buffer, nameStart, nameLength));
    if (name === "Formation.deepfield" || name === "Inspection.json") {
      const bytes = new Uint8Array(buffer, dataStart, length);
      if (checksum(bytes) !== header.getUint32(offset + 14, true) || values.has(name)) {
        throw new Error("The baseline archive contains invalid data.");
      }
      values.set(name, JSON.parse(decoder.decode(bytes)));
    }
    offset = dataStart + length;
  }
  if (!values.has("Formation.deepfield") || !values.has("Inspection.json")) {
    throw new Error("The baseline needs Formation.deepfield and Inspection.json.");
  }
  return {library: values.get("Formation.deepfield"), inspection: values.get("Inspection.json")};
}

export async function readStudioFiles(files) {
  if (files.some((file) => file.size > limit)) throw new Error("Choose files no larger than 64 MiB.");
  if (files.length === 1 && /\.zip$/i.test(files[0].name)) return readStudioArchive(await files[0].arrayBuffer());
  const field = files.find((file) => /\.deepfield$/i.test(file.name));
  const metadata = files.find((file) => /\.json$/i.test(file.name));
  if (!field) throw new Error("Choose a Deep field file. For an inspection, also choose Inspection.json.");
  if (metadata && metadata.size > 8192) throw new Error("The inspection metadata is too large.");
  return {
    library: JSON.parse(await field.text()),
    inspection: metadata ? JSON.parse(await metadata.text()) : null,
  };
}

export async function readFormationPlan(file) {
  if (file.size > limit) throw new Error("Choose a formation plan no larger than 64 MiB.");
  return JSON.parse(await file.text());
}

export function readInspection(metadata, library) {
  if (!metadata) return null;
  const [recipe] = library.formations;
  if (!recipe || library.formations.length !== 1 || metadata.version !== 1
      || metadata.formation !== recipe.id || metadata.seed !== recipe.seed) {
    throw new Error("The inspection settings and formation recipe do not match.");
  }
  const parse = (key, min, max) => {
    const value = metadata[key];
    if (!Number.isFinite(value) || value < min || value > max) throw new Error("Invalid inspection setting " + key + ".");
    return value;
  };
  const mode = typeof metadata.view === "string" ? metadata.view.toLowerCase() : "";
  if (!["rendered", "stars", "gas", "dust", "skeleton"].includes(mode)
      || typeof metadata.show_bounds !== "boolean" || typeof metadata.follow_center !== "boolean") {
    throw new Error("The inspection uses unsupported view settings.");
  }
  const degrees = 180 / Math.PI;
  return {
    view: {
      azimuth: Math.max(-360, Math.min(360, parse("azimuth_radians", -6.284, 6.284) * degrees)),
      elevation: Math.max(-90, Math.min(90, parse("elevation_radians", -1.571, 1.571) * degrees)),
      distance: parse("camera_distance_radii", 0.25, 13),
      exposure: Math.max(.05, parse("exposure", .0499, 8)),
      channels: mode,
      bounds: metadata.show_bounds,
      follow: metadata.follow_center,
    },
    time: parse("seconds", 0, recipe.motion.duration_seconds),
  };
}

export function downloadStudioFile(filename, blob) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function exportLibrary(library) {
  const name = library.name.replace(/[<>:"/\\|?*\p{Cc}]/gu, "").trim() || "Deep field";
  downloadStudioFile(name + ".deepfield", new Blob([JSON.stringify(library, null, 2)], {type: "application/json"}));
}

export async function exportBaseline(canvas, {recipe, view, time}, manifest, spatialSamples) {
  const image = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!image) throw new Error("The browser could not save the preview.");
  const metadata = {
    version: 1,
    formation: recipe.id,
    seed: recipe.seed,
    physical_pixels: [canvas.width, canvas.height],
    spatial_samples: spatialSamples,
    seconds: time,
    azimuth_radians: view.azimuth * Math.PI / 180,
    elevation_radians: view.elevation * Math.PI / 180,
    camera_distance_radii: view.distance,
    exposure: view.exposure,
    show_bounds: view.bounds,
    follow_center: view.follow,
    view: view.channels[0].toUpperCase() + view.channels.slice(1),
  };
  const recipeFile = {...manifest, name: "Formation baseline", formations: [recipe]};
  downloadStudioFile(recipe.id + "-baseline.zip", storedZip([
    ["Formation.png", new Uint8Array(await image.arrayBuffer())],
    ["Formation.deepfield", encoder.encode(JSON.stringify(recipeFile, null, 2))],
    ["Inspection.json", encoder.encode(JSON.stringify(metadata, null, 2))],
  ]));
}

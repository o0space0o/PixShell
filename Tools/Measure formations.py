"""Measure PixShell reference formations without copying their image pixels.

Run with Blender's bundled Python and supply the reference and output folders.
An optional CSV accepts source,x_norm,y_norm,visual_class,label. Coordinates
refer to the displayed raster, with the origin at its upper-left corner.
"""

import argparse
from collections import Counter
import csv
import hashlib
import json
import os
from pathlib import Path
import sys


_BLENDER_DLLS = None
if os.name == "nt":
    for ancestor in Path(sys.executable).resolve().parents:
        if (ancestor / "blender.exe").is_file():
            _BLENDER_DLLS = os.add_dll_directory(str(ancestor))
            break

try:
    import numpy as np
    import OpenImageIO as oiio
except ImportError as error:
    raise SystemExit("Run this tool with Blender's bundled Python (NumPy and OpenImageIO).") from error


FORMATS = {".jpg", ".jpeg", ".png", ".webp"}
LUMINANCE = np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
COMPONENT_FIELDS = (
    "source", "component", "x_px", "y_px", "x_norm", "y_norm", "area_px",
    "left_px", "top_px", "right_px", "bottom_px", "major_fwhm_px",
    "minor_fwhm_px", "minor_major_ratio", "pa_deg_clockwise_from_right",
    "peak_x_px", "peak_y_px", "peak_luma_linear", "sum_luma_linear",
    "r_fraction", "g_fraction", "b_fraction", "pixel_shape",
)
ANCHOR_FIELDS = ("source", "x_norm", "y_norm", "visual_class", "label")
MATCH_FIELDS = COMPONENT_FIELDS + ("anchor_x_norm", "anchor_y_norm", "visual_class",
                                    "label", "anchor_offset_px", "anchor_status")


def read_rgb(path):
    source = oiio.ImageInput.open(str(path))
    if source is None:
        raise ValueError(f"{path.name}: {oiio.geterror()}")
    try:
        spec = source.spec()
        orientation = spec.get_int_attribute("Orientation", 1)
        if spec.nchannels < 3:
            raise ValueError(f"{path.name}: expected an RGB image")
        encoded = source.read_image(0, 0, 0, 3, oiio.FLOAT)
    finally:
        source.close()
    if encoded is None:
        raise ValueError(f"{path.name}: decoder did not return pixels")
    # EXIF display transforms preserve the native resolution and sampling.
    orientations = {
        1: lambda pixels: pixels,
        2: lambda pixels: pixels[:, ::-1],
        3: lambda pixels: pixels[::-1, ::-1],
        4: lambda pixels: pixels[::-1, :],
        5: lambda pixels: pixels.transpose(1, 0, 2),
        6: lambda pixels: np.rot90(pixels, -1),
        7: lambda pixels: pixels.transpose(1, 0, 2)[::-1, ::-1],
        8: lambda pixels: np.rot90(pixels, 1),
    }
    if orientation not in orientations:
        raise ValueError(f"{path.name}: unsupported EXIF orientation {orientation}")
    encoded = orientations[orientation](encoded)
    return np.where(encoded <= 0.04045, encoded / 12.92, ((encoded + 0.055) / 1.055) ** 2.4)


def interpolation(centers, length):
    if len(centers) == 1:
        indices = np.zeros(length, dtype=np.intp)
        return indices, indices, np.zeros(length, dtype=np.float32)
    coordinates = np.arange(length)
    upper = np.searchsorted(centers, coordinates, side="right").clip(1, len(centers) - 1)
    lower = upper - 1
    span = centers[upper] - centers[lower]
    fraction = np.zeros(length, dtype=np.float32)
    np.divide(coordinates - centers[lower], span, where=span != 0, out=fraction)
    return lower, upper, fraction.clip(0.0, 1.0)


def local_background(rgb, luma, side):
    height, width = luma.shape
    sy = np.arange(0, height, side)
    sx = np.arange(0, width, side)
    ey = np.minimum(sy + side, height)
    ex = np.minimum(sx + side, width)
    tiles = np.empty((len(sy), len(sx), 5), dtype=np.float32)
    for row, (top, bottom) in enumerate(zip(sy, ey)):
        for column, (left, right) in enumerate(zip(sx, ex)):
            samples = np.s_[top:bottom:2, left:right:2]
            quartiles = np.percentile(luma[samples], [25, 50, 75])
            tiles[row, column, :3] = np.median(rgb[samples], axis=(0, 1))
            tiles[row, column, 3] = quartiles[1]
            tiles[row, column, 4] = 0.7413 * (quartiles[2] - quartiles[0])

    left, right, dx = interpolation((sx + ex - 1) * 0.5, width)
    top, bottom, dy = interpolation((sy + ey - 1) * 0.5, height)
    horizontal = (1.0 - dx[None, :, None]) * tiles[:, left] + dx[None, :, None] * tiles[:, right]
    dy = dy[:, None, None]
    return (1.0 - dy) * horizontal[top] + dy * horizontal[bottom]


def regions(mask):
    """Return each 8-connected group as horizontal spans."""
    roots = []

    def find(label):
        while roots[label] != label:
            roots[label] = roots[roots[label]]
            label = roots[label]
        return label

    all_spans = []
    previous = []
    for y, row in enumerate(mask):
        edges = np.flatnonzero(np.diff(row, prepend=False, append=False)).tolist()
        current = []
        cursor = 0
        for start, end in zip(edges[::2], edges[1::2]):
            label = len(roots)
            roots.append(label)
            while cursor < len(previous) and previous[cursor][1] < start:
                cursor += 1
            for other_index in range(cursor, len(previous)):
                other_start, _, other_label = previous[other_index]
                if other_start > end:
                    break
                first, second = sorted((find(label), find(other_label)))
                roots[second] = first
            current.append((start, end, label))
            all_spans.append((y, start, end, label))
        previous = current

    groups = {}
    for y, start, end, label in all_spans:
        groups.setdefault(find(label), []).append((y, start, end))
    return groups.values()


def pixel_shape(area, major, ratio, touches_border):
    if touches_border:
        return "edge_clipped"
    if area < 7 or major < 2.2:
        return "compact"
    if ratio < 0.43:
        return "elongated"
    return "rounded" if ratio >= 0.74 else "elliptical"


def measure(path, tile_size, min_peak, min_wing, min_area):
    rgb = read_rgb(path)
    luma = rgb @ LUMINANCE
    height, width = luma.shape
    background = local_background(rgb, luma, tile_size)
    signal = luma - background[:, :, 3]
    noise = background[:, :, 4]
    wings = signal >= np.maximum(min_wing, 2.4 * noise)
    seeds = signal >= np.maximum(min_peak, 5.0 * noise)
    # A bright body can occupy enough of a tile that its internal gradient
    # raises the local variation estimate. Retain its high-contrast core.
    wings |= (luma >= 0.30) & (signal >= max(min_wing, 0.065))
    seeds |= (luma >= 0.38) & (signal >= max(min_peak, 0.115))
    detected = []
    for spans in regions(wings):
        area = sum(end - start for _, start, end in spans)
        if area < min_area or not any(seeds[y, start:end].any() for y, start, end in spans):
            continue
        y = np.repeat([row for row, _, _ in spans], [end - start for _, start, end in spans])
        x = np.concatenate([np.arange(start, end) for _, start, end in spans])
        weights = signal[y, x].astype(np.float64)
        total = weights.sum()
        x_center = (x @ weights) / total
        y_center = (y @ weights) / total
        dx = x - x_center
        dy = y - y_center
        xx = ((dx * dx) @ weights) / total
        xy = ((dx * dy) @ weights) / total
        yy = ((dy * dy) @ weights) / total
        eigenvalues = np.linalg.eigvalsh([[xx, xy], [xy, yy]])
        minor, major = 2.35482 * np.sqrt(eigenvalues.clip(0.0))
        ratio = float(minor / major) if major > 0 else 0.0
        pa = (0.5 * np.degrees(np.arctan2(2.0 * xy, xx - yy))) % 180.0
        peak = int(weights.argmax())
        left, right = int(x.min()), int(x.max())
        top, bottom = int(y.min()), int(y.max())
        clipped = left == 0 or right == width - 1 or top == 0 or bottom == height - 1
        color = np.maximum(0.0, rgb[y, x] - background[y, x, :3]).sum(axis=0, dtype=np.float64)
        color /= max(float(color.sum()), np.finfo(np.float64).eps)
        detected.append(dict(zip(COMPONENT_FIELDS, (
            path.name, "", float(x_center), float(y_center), float((x_center + 0.5) / width),
            float((y_center + 0.5) / height), area, left, top, right, bottom, float(major),
            float(minor), ratio, float(pa) if major >= 2.2 and ratio < 0.90 else "",
            int(x[peak]), int(y[peak]), float(weights[peak]), float(total),
            *map(float, color), pixel_shape(area, major, ratio, clipped),
        ))))

    detected.sort(key=lambda component: (component["y_px"], component["x_px"]))
    for index, component in enumerate(detected, start=1):
        component["component"] = f"{path.name}#{index:05}"
    return detected, (width, height)


def read_anchors(path):
    with path.open(newline="", encoding="utf-8-sig") as file:
        reader = csv.DictReader(file)
        if not set(ANCHOR_FIELDS).issubset(reader.fieldnames or ()):
            raise ValueError(f"{path.name}: expected CSV columns {', '.join(ANCHOR_FIELDS)}")
        for row in reader:
            x, y = float(row["x_norm"]), float(row["y_norm"])
            if not (0.0 <= x <= 1.0 and 0.0 <= y <= 1.0):
                raise ValueError(f"{path.name}: row {reader.line_num} has a non-normalized coordinate")
            yield row, x, y


def match_anchors(path, measurements):
    for anchor, x, y in read_anchors(path):
        source = anchor["source"]
        if source not in measurements:
            raise ValueError(f"{path.name}: unknown reference file {source}")
        components, (width, height) = measurements[source]
        px, py = x * width - 0.5, y * height - 0.5

        def distance(component):
            return float(np.hypot(component["x_px"] - px, component["y_px"] - py))

        inside = [component for component in components
                  if component["left_px"] - 0.5 <= px <= component["right_px"] + 0.5
                  and component["top_px"] - 0.5 <= py <= component["bottom_px"] + 0.5]
        match = min(inside or components, key=distance, default=None)
        if not inside and match is not None:
            extent = np.hypot(match["right_px"] - match["left_px"] + 1,
                              match["bottom_px"] - match["top_px"] + 1)
            tolerance = min(max(6.0, 0.01 * min(width, height)), 0.5 * extent + 4.0)
            if distance(match) > tolerance:
                match = None
        yield {
            **(match or {"source": source}),
            "anchor_x_norm": x,
            "anchor_y_norm": y,
            "visual_class": anchor["visual_class"],
            "label": anchor["label"],
            "anchor_offset_px": distance(match) if match is not None else "",
            "anchor_status": "inside_bounds" if inside else ("nearby" if match else "unmatched"),
        }


def summarize(path, components, dimensions):
    counts = Counter(component["pixel_shape"] for component in components)
    quantiles = {}
    for field in ("area_px", "major_fwhm_px", "minor_major_ratio", "peak_luma_linear"):
        values = [component[field] for component in components]
        quantiles[field] = (
            dict(zip(("p10", "median", "p90"), map(float, np.percentile(values, [10, 50, 90]))))
            if values else None
        )
    return {
        "source": path.name,
        "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        "width_px": dimensions[0],
        "height_px": dimensions[1],
        "components": len(components),
        "pixel_shape_counts": dict(sorted(counts.items())),
        "quantiles": quantiles,
    }


def write_rows(path, fields, rows):
    with path.open("w", newline="", encoding="utf-8") as file:
        writer = csv.DictWriter(file, fieldnames=fields)
        writer.writeheader()
        for row in rows:
            writer.writerow({key: format(value, ".8g") if isinstance(value, float) else value
                             for key, value in row.items()})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference_folder", type=Path)
    parser.add_argument("output_folder", type=Path)
    parser.add_argument("--anchors", type=Path, help="Optional reviewed anchor CSV")
    parser.add_argument("--tile-size", type=int, default=64)
    parser.add_argument("--min-peak", type=float, default=0.010)
    parser.add_argument("--min-wing", type=float, default=0.003)
    parser.add_argument("--min-area", type=int, default=3)
    options = parser.parse_args()
    if not (8 <= options.tile_size and 0 < options.min_wing < options.min_peak <= 1
            and options.min_area > 0):
        parser.error("Use a tile size of at least 8, 0 < min-wing < min-peak <= 1, and min-area > 0.")
    if not options.reference_folder.is_dir():
        parser.error("Reference folder does not exist.")
    files = sorted(path for path in options.reference_folder.iterdir()
                   if path.is_file() and path.suffix.lower() in FORMATS)
    if not files:
        parser.error("Reference folder contains no JPG, PNG, or WebP images.")

    measurements = {}
    summaries = []
    for path in files:
        components, dimensions = measure(path, options.tile_size, options.min_peak,
                                         options.min_wing, options.min_area)
        measurements[path.name] = (components, dimensions)
        summaries.append(summarize(path, components, dimensions))
        print(f"{path.name:<12} {dimensions[0]:4} x {dimensions[1]:<4} {len(components):5} components")
    matches = list(match_anchors(options.anchors, measurements)) if options.anchors else None
    totals = Counter(match["anchor_status"] for match in matches) if matches is not None else None
    report = {
        "parameters": {
            "tile_size_px": options.tile_size, "min_peak_linear": options.min_peak,
            "min_wing_linear": options.min_wing, "min_area_px": options.min_area,
        },
        "units": "Displayed raster, upper-left origin, 0-based pixel centers. Normalized coordinates "
                 "use the image edges. Sizes are Gaussian-equivalent intensity-moment FWHMs.",
        "method": "Decode assumed sRGB, subtract interpolated tile median background, "
                  "grow 8-connected masks using robust local noise and retain high-contrast bright cores.",
        "limitations": "Display RGB describes appearance, not calibrated flux or physical identity. "
                       "Touching objects, diffraction spikes, and lens features can share a mask. "
                       "Faint or broad structure can fall below the thresholds. Curated labels "
                       "remain visual observations and are never inferred from pixel shape.",
        "files": summaries,
        "anchor_status_counts": totals,
    }
    options.output_folder.mkdir(parents=True, exist_ok=True)
    write_rows(options.output_folder / "components.csv", COMPONENT_FIELDS,
               (component for components, _ in measurements.values() for component in components))
    if matches is not None:
        write_rows(options.output_folder / "anchor matches.csv", MATCH_FIELDS, matches)
    (options.output_folder / "summary.json").write_text(json.dumps(report, indent=2) + "\n",
                                                         encoding="utf-8")


if __name__ == "__main__":
    main()

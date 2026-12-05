# Measuring reference formations

Run the analyzer from the PixShell project folder with Blender’s bundled Python. It reads JPG, PNG, and WebP files at their native resolution and writes numeric tables.

```powershell
$blenderPython = 'C:\Program Files\Blender Foundation\Blender 5.0\5.0\python\bin\python.exe'
& $blenderPython '.\Tools\Measure formations.py' `
    'C:\Path\To\Your\Reference Images' "$env:TEMP\PixShell reference measurements"
```

Adjust the Blender interpreter and reference image paths for your installation. Pass `--anchors` with your own reviewed anchor CSV to match measurements to hand-selected points. The default configuration uses 64-pixel background tiles, a 0.010 linear brightness threshold for bright pixels, a 0.003 threshold for the surrounding mask, and a minimum area of three connected pixels. The analyzer also accounts for local background variation.

| File in `Reference` | Contents |
| --- | --- |
| `Measured sources.csv` | 36,708 measured masks across the five reference files |
| `Photograph formation anchors.csv` | 34 visually reviewed examples with source and normalized image coordinates |
| `Photograph formation matches.csv` | Measurements linked to the reviewed examples, with match distance and status |
| `Photograph measurement summary.json` | Input hashes, dimensions, thresholds, shape counts, and per-image quantiles |

Coordinates start at the upper-left. Pixel centers are numbered from zero. Normalized coordinates use the image edges. Position angle runs clockwise from image right and is omitted when the mask is nearly round. Major and minor widths are Gaussian-equivalent widths calculated from the mask’s intensity moments. Peak brightness and RGB fractions are derived from background-subtracted, linearized display RGB.

| Reviewed example | Measured major × minor | What to reproduce procedurally |
| --- | ---: | --- |
| Pale cyan spiral in `_0.jpg` | 38.1 × 32.0 px | Broad disk with an open, uneven spiral and changes in color along its arms |
| Thin warm disk in `_0.jpg` | 27.1 × 7.3 px | Inclined disk with a concentrated center and tapered ends |
| Warm central spheroid in `_1.webp` | 40.3 × 32.8 px | Bright nucleus surrounded by a smoother, elongated body |
| Blue tangential arc in `_1.webp` | 117.3 × 6.6 px | Thin, isolated curved structure, with the arc width far below its length |

The measurements describe the displayed images. Closely projected objects can merge into one mask, and a star’s diffraction spikes can dominate its measured width. Positional matches identify candidate masks near the reviewed feature. The visual labels come from review and may include uncertain blends. The warm pair in `_1.webp` has no confident single-mask match. `_1.jpg` and `_2.jpg` overlap the same sky field, so measure both for display comparison and use one underlying scene when estimating formation frequencies.

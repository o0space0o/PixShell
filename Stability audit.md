# PixShell 0.17.0 stability audit

## Tested configuration

| Field | Verified configuration |
| --- | --- |
| Device | Microsoft Windows Dev Kit 2023 |
| Processor and architecture | Snapdragon Compute Platform, ARM64 |
| Graphics | Qualcomm Adreno 8cx Gen 3, Direct3D 11 |
| Memory | 31.41 GiB available to the system |
| Operating system | Windows 11 Pro, build 26300 |
| Display | 1920 × 1080 connected display |
| Build and execution | Optimized native ARM64 MSVC build, software and Direct3D comparison |

## Photographic deep field

The bundled library contains 32,768 unique recipes across 112 catalog types and 12 cloud geometries. Its fourth-revision recipes include 849 elliptical orbits and 1,517 ellipticals with dust lanes. Native authoring regenerated it byte for byte, and native inspection reproduced the same file. The uncompressed library's SHA-256 is `ef1ff5bcd9fae0d66765ad6c23d8950ddec2ec9f387fbecf39f26b446f6825ba`. [Hubble's observation of dust in NGC 1316](https://science.nasa.gov/missions/hubble/hubble-spies-cosmic-dust-bunnies/)

Direct3D 11 rendered six 7680 × 4320 frames at the opening, during the journey, and in two distant regions. The checked views each rendered 208 resolved formations across five volumetric families and included separate compact stellar light. One run of the 8K capture process peaked at 5,415 MiB of sampled working set, including off-screen rendering and PNG preparation.

## Travel and rendering

The native rapid-travel check retained 208 resolved volumes at 0%, 50%, and 100% travel optimization. Visible prepared formations retained detail when their rank changed. Seeded cells stayed available through turns, and the Direct3D comparison confirmed reuse of textures while preserving optical layer order. Paused frames matched byte for byte.

The Full HD capture-and-readback loop averaged 48.17 ms per sample with a Full HD start and 80.73 ms when the test reused larger grids from an 8K start. Both figures include readback and RGB comparison. These measurements describe the capture harness and its visual verification workload.

## Application and browser checks

The release passed 225 application tests and 66 formation tests on native ARM64. The x64 and WebAssembly build checks passed, and package inspection verified the ARM64 and x64 executables and bundled field. Microsoft Edge passed the staged browser suite and formation, rendering, and MP4 checks. Focused Chromium, Firefox, and WebKit checks also passed. See the [build and verification instructions](README.md#verification) for the automated and hardware commands.

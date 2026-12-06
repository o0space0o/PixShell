# PixShell

PixShell is a free, open-source app for exploring a procedurally generated universe. Follow a guided journey through changing star fields, steer the camera yourself, or build a field of your own in Formation studio.

[Explore in your browser](https://o0space0o.app/) · [Install from the Microsoft Store](https://apps.microsoft.com/detail/9MZ6WTZ6CT1P) · [Join the community](https://o0space0o.app/community)

![PixShell's photographic deep field showing spiral and elliptical galaxies among thousands of stars](<Studio/Images/Deep field.png>)

## Get started

1. Open the website or install PixShell from the Microsoft Store. Both editions start in the bundled **PixShell photographic deep field**. The journey and looping guide begin together. Use **Guide → Skip** to go straight to Travel.
2. Open **Travel → Navigation** to change speed, route, camera angle, or the travel optimization level. Use the movement keys to take over, or use the on-screen flight controls on a touch device.
3. Use **Display** to adjust interface scale. Hide the controls for an unobstructed view and restore them from the title bar.
4. Open **Universe → Formation studio → Catalog** to find a formation and add it to your library. Open **Capture** to save a PNG or export a silent MP4 on a supported device.

The Store app supports Windows 11 build 22621 or later on ARM64 and x64. The release targets 8 GB of RAM and recommends 16 GB. The default GPU mode requires Direct3D 11 feature level 11.0 or higher. A separately selectable CPU mode renders in software. Live PixShell in the Windows app uses the Microsoft Edge WebView2 Runtime and an internet connection.

## PixShell 0.17.0

- The bundled photographic field contains 32,768 distinct recipes spanning 112 catalog types and 12 cloud geometries. Its seed varies each time you launch, and the engine generates additional regions as you travel.
- The **Travel optimization** slider runs from 0% to 100%. The renderer keeps prepared detail through turns and reuses GPU textures as visible models change. Large fields generate more stars in new regions.
- Formation studio supports three-dimensional orbits, editable generation plans, and the fourth recipe revision for elliptical galaxies. [Formation studio guide](Studio/README.md) · [Observation references](Studio/Catalog.md#compare-rendered-studies-with-observations)

## Explore a deep field

In **Universe → Deep field**, use **Import** to load an existing `.deepfield` file. In **Formation studio**, use **Library → Use field** to fly through the library you have open. The active library supplies the formations for that journey. The format stores each recipe’s shape, light, and motion and accepts up to 32,768 recipes per file, with a 64 MiB limit. Export the library to keep editing it on Windows or the web.

On Windows, `pixshell --deep-field "My deep field.deepfield" --journey` opens a saved field and starts the survey. The survey curve changes yaw, pitch, and roll through smoothly joined waypoints. Use `--universe-seed HEX_SEED` to replay the layout and route. The generator reads recipe revisions 1–4 and preserves the revision saved in each library.

Deep Field travel uses a stable Cruise scale for each library. Very close formations fade continuously on approach. Small authored objects sit at larger distances in mixed galaxy surveys, and the renderer retains distant stellar light. At extreme speeds each frame samples the camera’s new position in the seeded field.

Libraries with at least 4,096 recipes can show larger, inclined spiral galaxies on both sides of the starting route when they contain suitable dust-rich models. Newly visited regions can also contain large disks. Their positions stay fixed in space and their light fades gradually on close or fast approaches. The travel camera keeps its field of view.

The engine checks which formations intersect the viewing frustum before allocating resolved volume slots. Dense fields reserve detail for the strongest visible member of each available family. Nearby volumes use 120 samples per axis. Prominent disks can use 160, with half the vertical samples concentrated through the disk so thin dust lanes absorb light precisely.

An unresolved formation contributes a detector-sized trace of its emitted light. The resolved recipe supplies the visible shape, dust, and stellar structure as the camera approaches. The detector footprint stays small even while a volume is preparing. Small changes in ranking keep the current volume visible. Pausing the scene also pauses the visibility transition, while preparation can continue in the background.

Deep Fields with at least 16,384 recipes can resolve up to 208 formations at once on Windows and up to 24 in the browser. Small formations use 32-, 48-, or 64-sample grids chosen by their projected size in physical pixels. Refinement blends two samplings of the same volume at the same animated pose. Smaller libraries use six visible volumes. Every field has two preparation slots.

Formation studio opens with eight starter presets. The **Catalog** tab has 112 selectable studies of galaxies, globular clusters, stellar photospheres, and nebulae and clouds. Use **Category**, **Group**, or **Find type**, then select **Add formation** to add an editable copy. **Load first 40** opens a collection spanning all six generator families and all 12 cloud geometries. [Formation catalog and first-flight list](Studio/Catalog.md)

The inspector shows up to four settings per page. Use **Page ›** in Windows or **Next settings page** on the web to see more. Under **Shape**, select **Formation** to change the generator family. Use **Catalog** to select a specific type such as an E6 elliptical, an M6 V star, or the Helix Nebula study. [Formation studio guide](Studio/README.md)

Travel generates adjoining regions from one seed. A fresh launch or field import takes a new seed from the current date and time. Returning to a region with the same seed recovers its layout. The engine draws on the active library when generating those regions.

## Window and guide

The window opens over the active display's work area. Drag the particle title bar to move it. Use its controls to minimize, maximize, restore, or close. **Hide controls**, next to Minimize, leaves the space view and title bar visible. **Show controls** restores your panel and guide step. Drag an edge or corner to resize. Native Windows hit testing preserves title-bar drag, double-click maximize, and keyboard window controls.

The guide starts during the automatic journey and loops while open. It walks through the camera, manual and automatic travel, input, rendering, window controls, and the live edition. **Pause** and **Resume** control autoplay. **Next** and **Back** wrap in either direction. **Replay** begins again and **Skip** opens Travel.

The main Windows dial opens **Guide**, **Travel**, **Universe**, **Capture**, **Controls**, **Display**, and **About**. **Travel → Navigation** contains route style, camera angle, and speed. **Universe** groups the saved field and formation editor. **Controls** groups keyboard and mouse controls. Universe and Controls expand a second dial when there is room. Each parent page keeps its sections accessible in a compact window. The transition moves the existing particles into the dial, then forms the next view. Hiding controls keeps the open page. With Windows client-area animations disabled, the menu updates immediately.

**Tab** and **Shift+Tab** move keyboard focus. **Enter** activates a focused control. The menu exposes control names, positions, action roles, focus, and current guide or page text to Windows accessibility clients. Open **Controls → Keyboard** to change or restore shortcuts. **Controls → Mouse** explains the local pointer and camera controls. On a successful shortcut change PixShell stores the bindings in `%LOCALAPPDATA%/PixShell/Shortcuts.txt`.

In **Display**, select **Interface scale** to cycle between 85%, 100%, 125%, and 150%. Windows saves the selection locally. Display shows the physical frame, Windows scale, and standard minimum window size. The window uses a 640 × 480 minimum client size in Windows logical pixels when the monitor work area can fit it.

## Travel controls

| Input | Action |
| --- | --- |
| W / S | Move forward / backward |
| A / D | Move left / right |
| E / Q | Move up / down |
| Arrow keys or hold the right mouse button and move a relative mouse | Look in any direction |
| Z / C | Roll counterclockwise / clockwise |
| Shift | Increase travel speed eightfold |
| Ctrl + movement | Cruise between galaxies at up to 3.6 million light-years per second |
| Ctrl + Shift + movement | Long-range travel at up to 360 million light-years per second |
| J | Start or stop the continuous curved journey |
| Minus / equals, or numpad minus / plus | Decrease or increase journey speed |
| F1 / F2 | Replay the guide / show or hide navigation |
| Manual steering or movement | Take control from the journey |
| Home | End the journey and reset position, orientation and momentum |
| Esc | Return to Universe from Formation studio, or exit from the space view |

During a close pass, PixShell bends the apparent light of nearby galaxies outward from the center of the view. Their apparent size and intensity are bounded, and the crossed source fades near its center and returns as you move away. The effect acts on projection while the camera continues along its route. Distant stars shift with camera position and gradually give way to new sources. The field of view is fixed.

The journey starts in the direction you are looking. Use **Faster** and **Slower** for manual or automatic travel. Cruise is the starting speed. Beyond the named speeds, each press doubles or halves the selected rate until numeric precision or the world coordinate range is reached. Open **Travel → Navigation** for the selected rate, five route styles, and five camera angles. The journey continues until you stop it. Launch with `--manual` to take the controls from the start. Minimizing or opening the embedded website pauses native travel until you return to it.

**Travel optimization** in **Travel → Navigation** runs from 0% to 100% and saves its level on the current device. Higher settings let imported fields reuse the visible formation selection for longer between frames. Sharp turns, large moves, and viewport changes refresh the selection immediately. All levels continue rendering the current position, lighting, and motion of every visible formation. The built-in catalog can trim spare region storage at high speeds without changing galaxy shading.

## Capture screenshots and video

![PixShell's Capture panel showing resolution, duration, frame rate, quality, and export controls](<Studio/Images/Capture controls.png>)

Open **Capture** on the website, in Live PixShell, or in the installed app. **Screenshot** saves a lossless PNG at the current viewport size. Use **Ctrl+F8** from the current view. **Controls** offers **Included** or **Space only** for both formats. Exports leave out the operating-system pointer.

Choose a duration from **5 to 120 seconds**, resolution from **720p to 4K**, and one of three bitrate presets before selecting **Export MP4**. Lower resolutions offer 24, 30, or 60 fps. 4K offers 24 or 30 fps. Use **Ctrl+F9** to start a silent H.264 export from the current view. Travel uses the current camera and journey settings. Formation studio preserves the softened background and records the animation if preview playback is running.

An included interface keeps the particle controls as they appeared when the export began. When the aspect ratios differ, the video fits the full view with black margins. The app remains usable during export. Open **Capture**, or press **Ctrl+F9** during the export, to see frame progress. **Cancel** stops the export before an unfinished file is saved. Settings apply to the current session.

The clip advances at a fixed simulation step and encoding runs independently of playback pace. Windows Media Foundation uses a hardware H.264 encoder in GPU mode and software rendering and encoding in CPU mode. The website and Live PixShell use the browser’s local WebCodecs H.264 encoder and save through the browser’s download flow. Browser support depends on the device, codec, resolution, and frame rate. Capture reports when an encoder or configuration is unavailable and still offers PNG screenshots. [Microsoft H.264 encoder](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder) · [WebCodecs VideoEncoder](https://developer.mozilla.org/en-US/docs/Web/API/VideoEncoder)

## Website, ownership, and support

In **About**, **Live PixShell** opens the official site across the full window. The domain appears in the particle title bar, which shares the moving space view with the page. It includes **Return to PixShell**, hide and show controls, and the Windows minimize, maximize, restore, and close buttons. Drag a free area of the title bar to move the window. Opening the live edition is explicit. WebView2 uses a separate local profile. During loading or if the live caption is unavailable, the desktop title bar provides **Return to PixShell**.

Documentation, Privacy, Terms, and License are available as particle pages in **About**. The privacy page also links to the web notice. **About → Microsoft Store** opens the free Windows listing. From the embedded website, choose **Return to PixShell** to use the Windows app’s Store link. [PixShell privacy notice](https://o0space0o.app/pixshell-privacy) · [Microsoft Store](https://apps.microsoft.com/detail/9MZ6WTZ6CT1P)

Choose **Community** in About or visit the community page to find the project, share ideas, ask questions, and report bugs. Contributions are welcome under the same license as the project. [Community](https://o0space0o.app/community) · [Discussions](https://github.com/o0space0o/PixShell/discussions) · [Issues](https://github.com/o0space0o/PixShell/issues) · [Contributing](CONTRIBUTING.md)

Thienpont Kevin owns the original code and publishes it under the MIT License. Third-party components retain their own licenses. [MIT License](LICENSE) · [Copyright and notices](COPYRIGHT.md) · [Source code](https://github.com/o0space0o/PixShell)

## Browser edition

The website, Live PixShell, and the installed release share the same menu sections, travel controls, formation recipes, and library format. The web engine runs the shared Rust software renderer as WebAssembly and builds signed regions on demand in a bounded cache. **Display** shows the physical viewport, rendered frame, and canvas presentation. Maximum pixels is the default, with a limit of 8,294,400 pixels per frame and 5,120 per axis. Full HD and Balanced offer smaller render budgets. [Web engine build and checks](Web/Engine/README.md)

**Display → Interface scale** offers 85%, 100%, 125%, and 150% independently of render resolution. The browser saves both display preferences locally. The space view requires at least 384 × 360 CSS pixels. A smaller view shows the current size and the requirement, and the menus return once the view fits. Open **Controls → Keyboard** to manage shortcuts or **Controls → Mouse** for mouse and touch instructions. Live PixShell in Windows uses a separate browser profile for site data.

The web space view requires WebAssembly and module workers. Browsers without worker canvas support start in Standard canvas mode. It uses the same engine with frame presentation on the main thread. If worker canvas initialization fails, **Use standard canvas** is available as a separate action. Privacy and Community pages can be read with JavaScript disabled. [OffscreenCanvas browser support](https://developer.mozilla.org/en-US/docs/Web/API/HTMLCanvasElement/transferControlToOffscreen)

## Build and run

Use the native ARM64 or x64 MSVC Rust toolchain (Rust 1.88 or later), Visual Studio C++ Build Tools for the target architecture, and the Windows SDK. [Microsoft's Rust setup guide](https://learn.microsoft.com/en-us/windows/dev-environment/rust/setup)

```powershell
cargo build --release --locked -p pixshell
.\target\release\pixshell.exe --mode gpu
.\target\release\pixshell.exe --mode cpu
```

In CPU mode the app presents through Windows GDI. If the selected renderer fails, PixShell reports the error. Use `--version` to identify the build, `--resources` to list the registered components and execution modes, and `--help` for launch options.

### Build the browser edition

Install the `wasm32-unknown-unknown` Rust target and Node.js. From the project root, run `& './Tools/Build web release.ps1'` in PowerShell. The script validates the release marker and engine, then prints the path to the completed web assets. [Web engine build and checks](Web/Engine/README.md)

For official site releases, `-IncludeCompanionPolicy` expects the deployment workspace’s separate companion policy files. It packages the existing `/Privacy.html` beside PixShell’s `/pixshell-privacy`. Verify the homepage and `/release.json` after publication. The Windows build setting `PIXSHELL_LIVE_URL=https://o0space0o.app/` enables the official release check at startup and in **About**. The app checks the product and compares the published version with its installed version. [Store packaging](Store/Packaging.md)

## Engine

- `camera` stores position in signed 1,024-light-year sectors with double-precision local offsets. A normalized quaternion represents orientation. Critically damped mouse and keyboard turns soften changes in angular velocity. Quaternion midpoint integration follows the camera arc in increments at most 1/120 second at display frame intervals.
- `journey` continuously steers toward a heading with seeded yaw, pitch, and bank that vary on two timescales. The heading stays within a forward cone around the starting direction. Speed changes ease toward the selected rate.
- `sky` combines distant starlight, galaxy populations, and lensing clusters. It hashes launch time with process randomness once per session. The layers use a camera-relative 60° vertical field of view with horizontal coverage set by the viewport aspect ratio. Projection preserves subpixel positions and uses physical pixels.
- `astronomy` generates distant stars from the launch seed and signed world cells. It projects each visible star relative to the camera. Smooth distance fades keep the view continuous as new stars appear and keep them away from the travel corridor.
- `cosmos` constructs the starting survey in contiguous slabs across up to eight CPU workers. It generates additional visible regions from their signed Cartesian coordinates and keeps a bounded, reusable cache around the camera. Local galaxy positions use half-light-year steps. Region culling accounts for orbits, and projection uses integer region differences to retain precision during long flights.
- `motion` evaluates each galaxy's orbit and spin from elapsed time and its catalog identity. The orbit planes, starting phases, spin axes, directions, and periods vary across galaxies. A galaxy starts at its catalog position and then follows a bounded path. Groups can drift together while members retain their own paths. The view uses accelerated periods of 44–135 seconds for orbits and 17–85 seconds for spins. [NASA orbital timescales](https://science.nasa.gov/learn/basics-of-space-flight/chapter1-1/)
- `encounter` applies the close-approach effect before either renderer receives the projected light. Its monotonic angular remap starts within 24 characteristic source radii. A softened distance limits magnification and inverse-square brightening. Resolved galaxies keep their relative emitter positions as the rendered group contracts. The effect is a visual approximation inspired by gravitational light bending. [NASA black hole visualization](https://science.nasa.gov/svs/isolated-black-hole-visualization/)
- `render` defines the particle contract and the CPU rasterizer. Two independent Gaussian widths support sharp stellar cores, elongated sources, and diffraction spikes. Both modes integrate narrow circular light profiles over each physical pixel while keeping their intrinsic widths. This stabilizes total light as the profile crosses the pixel grid. Both modes accumulate RGB in linear light and encode sRGB after accumulation. [Detector point-spread functions](https://www.stsci.edu/hst/instrumentation/wfc3/data-analysis/psf)
- `galaxy_profile` projects a world-space major axis and dims the unresolved core until the galaxy's shape becomes readable. A smooth size limit lets the resolved profile grow during a flyby. `galaxy_texture` and the Direct3D shader evaluate the resulting seeded material in each galaxy's local coordinates. The material uses a concentrated core, a shaped disk, localized dust attenuation, and texture frequencies enabled as the footprint resolves them. [Galaxy light profiles and structural decomposition](https://doi.org/10.1088/0004-6256/139/6/2097) · [Hubble and Webb spiral structure](https://science.nasa.gov/asset/webb/webb-and-hubbles-views-of-spiral-galaxy-ngc-1365/)
- `galaxy_volume` traces a local ray into a finite, inclined galaxy and integrates emissive material and wavelength-dependent dust absorption in 14 depth samples. The bulge, arms, dust, and young-star regions occupy different parts of the volume. Compact, authored, and cluster galaxies transition to this renderer during approach. Fine structure is enabled according to the projected sampling resolution. [Hubble's stellar nurseries in IC 1954](https://science.nasa.gov/missions/hubble/hubble-captures-stellar-nurseries-in-a-majestic-spiral/)
- `formation` assigns stable candidate identities. A seed-keyed permutation packs the material parameters into 32 bits. The family and subtype drive the nucleus, arm pattern, lopsidedness, and dust structure. Positions, sizes, inclinations, brightness, and colors add independent variation.
- `gpu` draws instanced stellar particles into a 16-bit floating-point accumulation buffer, then presents through a Direct3D 11 flip-model swap chain. `cpu` uses a reusable top-down GDI bitmap and updates touched pixels in linear light.
- `window` handles DPI-aware presentation, keyboard input and raw relative mouse input. Animation begins on the first rendered frame and keeps updating while the window is visible. The window waits for input when minimized. `registry` owns the build version, resource identifiers and mode selection.
- `interface` owns radial navigation, the guided tour, and page transitions. Its font module samples glyph coverage and places screen-space particles along the resulting shapes. The interface renders after the world in both native modes.
- `shortcuts` validates key assignments and updates local settings atomically. `accessibility` publishes native control semantics independently of the particle layer. `official` manages the separate browser surface and the verified public destinations.

## Procedural survey generator

The built-in survey engine also supplies the native scene export used by Blender. The following distances describe that survey's catalogs. Custom and bundled Deep Fields use their own recipe scales and regional spacing.

The stellar renderer uses a viewing shell from about 10.3 to 42.1 billion light-years. Stars are seeded by world position, so retracing a route recovers the same stellar population. As the camera advances, nearer sources fade before reaching the travel corridor and new sources fade in from farther regions. Two viewpoints over 84.2 billion light-years apart sample disjoint stellar populations. Bright sources retain short four-point diffraction spikes and compact cores. [Stellar brightness and distance](https://openstax.org/books/astronomy-2e/pages/17-1-the-brightness-of-stars) · [Hubble deep-field optics](https://science.nasa.gov/asset/hubble/hubble-deep-field-south-unveils-myriad-galaxies/)

Spiral, elliptical, and irregular galaxies populate the near survey between approximately 12 and 237 million light-years. Nearby forms include 12 fragmented spiral disks, 24 barred spirals, eight interacting pairs, and 28 lenticulars. Gold and coral older populations contrast with blue, teal, and rose features where young stars form. Approaching these galaxies reveals luminous filaments and galaxy-local dark lanes that turn with the disk. Spiral emitters are spaced along the length of the arms, with overlapping footprints that keep the arms continuous during a flyby. Lenticular bulges distribute detail across the spheroid. [Hubble Legacy Field galaxy examples](https://science.nasa.gov/asset/hubble/hubble-legacy-field-galaxies-across-time/) · [ESO Chandra Deep Field South](https://www.eso.org/public/images/eso0839a/) · [Edge-on galaxy structure](https://science.nasa.gov/missions/hubble/hubble-sees-galaxy-on-edge/)

Six progressively larger volumes add 51,564 compact galaxies out to 13.8 billion light-years. Compact profiles blend from unresolved cores into inclined disks, open spirals, elliptical profiles, and asymmetric bodies. The authored field fades between observer distances of 13.8 and 19 billion light-years, and the larger catalog's sources fade between 7.3 and 9.5 billion light-years from the camera. Traveling exposes the next part of the continuous field. [Hubble's deep fields](https://science.nasa.gov/mission/hubble/science/universe-uncovered/hubble-deep-fields/) · [NASA cosmic web](https://science.nasa.gov/universe/galaxies/large-scale-structures/)

The larger catalog divides space into regions about 2.15 billion light-years wide. Each region mixes the launch seed with its full signed X, Y, and Z coordinates. Its density combines two smooth spatial fields with weights 0.65 and 0.35. For normalized density `d`, a typical region generates `58 + round(268 × d²)` galaxy candidates with a mix of diffuse positions and elongated groups. Independent random draws set each galaxy's geometry, material, and exposure. The same field and coordinates cover faces, edges, and diagonal crossings. The travel range uses signed 64-bit camera sectors and is effectively open-ended at the available speeds.

Twelve seeded foreground clusters surround the viewer and contain elongated galaxies with gold and blue companions. A softened, single-image thin lens shifts and stretches selected background galaxies. The maximum strength keeps the ray map below critical magnification. During a flyby the camera deflects a galaxy's light as a continuous body so the disk's samples stay connected. Foreground cluster members keep direct light paths through the cluster lens. The galaxy references came from the images in `Pictures/PixShell`. [MACS J0416.1−2403](https://esahubble.org/images/heic1416a/) · [MACS J1149.5+2223](https://science.nasa.gov/asset/hubble/macs-j114952223/) · [Thin-lens reference](https://sites.astro.caltech.edu/~george/ay127/readings/Bartelmann_GravLensing.pdf)

Resolved galaxy light uses finite profiles distributed in three dimensions. Close volumetric rendering models emission and wavelength-dependent dust extinction within each galaxy. When a volume is visible, the renderers compose the light in depth order. Foreground dust attenuates background light using the luminance of the remaining transmission. The simulation uses Euclidean distances and art-directed galaxy colors, shapes, and exposures.

## Formation reference

The shared `pixshell-formation` library generates shape, density, and detail from a versioned recipe in local coordinates. The editor, command line, and web engine use the same recipe validation and seed handling. Their generator families cover spirals, barred spirals, ellipticals, globular clusters, stellar photospheres, and gas and dust clouds. [Formation studio guide](Studio/README.md)

Keep optional visual studies and generated formation maps in your local `Reference` folder. A fresh clone contains the procedural model and the tools needed to build and test it.

The [reference measurement tool](<Tools/Reference measurement guide.md>) produces background-subtracted centroid, size, axis ratio, orientation, peak brightness, and color measurements from your own reference images. The procedural model uses a wide apparent-size hierarchy with many small sources and a sparse tail of large resolved bodies.

NASA's 6200 × 6200 Hubble Ultra Deep Field was checked independently. The local measurement summary records 10,484 detected masks above the stronger reference threshold. The median major-axis width in that render is 4.63 pixels. These values describe detected display-space features. NASA's separate flythrough linked objects to redshift-derived distances, which requires observational information beyond the image. [Hubble Ultra Deep Field](https://svs.gsfc.nasa.gov/30946) · [NASA’s 3D flythrough](https://svs.gsfc.nasa.gov/30687/)

| Family | Resolved profiles |
| --- | --- |
| Spheroid | Compact, classic, extended envelope, boxy |
| Spiral | Open, barred, flocculent, one-sided |
| Irregular | Clumpy, unequal companion, lopsided, tidal fan |
| Inclined disk | Narrow dust lane, thick lenticular, warped, knotty |

Built-in spiral profiles use a seeded angular harmonic, a radial twist that changes the winding, and an offset dust lane. Formation studio recipes support one to eight arms for spirals and two to eight for barred spirals. Compact projections preserve arm count, width, and asymmetry from the recipe and attenuate fine contrast as the apparent disk shrinks. [Hubble's Whirlpool Galaxy](https://science.nasa.gov/mission/hubble/science/explore-the-night-sky/hubble-messier-catalog/messier-51/) · [Hubble's flocculent Sunflower Galaxy](https://science.nasa.gov/mission/hubble/science/explore-the-night-sky/hubble-messier-catalog/messier-63/)

## Blender scene

The Blender builder produces an editable `Blender/PixShell deep field.blend` starting survey. Open it in Blender 5 and press **F12** to render the composed exposure. Its two render layers limit diffraction to stars. Newly exported stars sample the exposure at the starting camera, and the snapshot saves galaxy lensing at the camera's apparent positions. Each rebuild generates a fresh layout. Logarithmic depth compression preserves starting directions and depth ordering. The renewing stellar field, expanding catalog, live journey, and new spiral arm shader run in native PixShell.

Run the builder against the native release executable to regenerate the file. It requests `--export-scene --surfaces` for the oriented galaxy materials. The original `--export-scene` command still writes the point emitter catalog. The Blender scene uses a 3840 × 2160, 16-bit PNG render with 64 Cycles samples. Context7 supplied the Blender Python and D3D11 reference documentation used during implementation. [Blender command-line options](https://docs.blender.org/manual/en/5.0/advanced/command_line/arguments.html) · [Blender Python API](https://docs.blender.org/api/current/bpy.types.Mesh.html) · [D3D11 instanced drawing](https://learn.microsoft.com/en-us/windows/win32/direct3d11/d3d10-graphics-programming-guide-input-assembler-stage-getting-started)

```powershell
& 'C:\Program Files\Blender Foundation\Blender 5.0\blender.exe' --background --python-exit-code 1 --python 'Blender/Build deep field.py' -- --pixshell 'target/release/pixshell.exe'
```

## Verification

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --release --locked
cargo test --release --locked hardware_renderers_agree_on_the_production_catalog -- --ignored --nocapture
```

The hardware test needs an interactive Windows session with a Direct3D 11 adapter. It compares GPU readback to the software raster and exercises native presentation calls from Full HD to 4K and 5120 × 1440. The flyby cases sample the approach to a generated lenticular galaxy, the center crossing, and the view back toward the galaxy after passing it. The journey cases start through Win32 keyboard dispatch, then compare frames at 48 seconds and five minutes and verify that a movement key restores manual travel. A final view moves 100 billion light-years while keeping the same orientation as at launch.

### Hardware record

The current stability audit records the Windows Dev Kit 2023 configuration, test results, and browser coverage. [Stability audit](<Stability audit.md>)

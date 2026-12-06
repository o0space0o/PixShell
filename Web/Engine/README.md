# PixShell web engine

The browser worker loads the production camera, Journey, formation library, projection, and software rasterizer as WebAssembly. Both editions use the same validated Deep Field format and formation recipes. The browser builds the spatial catalog on demand in a bounded cache. The worker keeps projection, formation baking, and space rendering off the browser's main interface thread.

Build from the PixShell root with Rust and the `wasm32-unknown-unknown` target installed.

~~~powershell
rustup target add wasm32-unknown-unknown
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path Web/Engine/Cargo.toml
node "Web/Engine/Check engine.mjs"
~~~

The output is `Web/Engine/target/wasm32-unknown-unknown/release/pixshell_web.wasm`. The worker passes two halves of a seed and receives opaque RGBA frames encoded directly by the renderer. Frame dimensions have a maximum of 5120 pixels per axis and 8,294,400 pixels in total. The worker rereads the frame pointer and memory buffer after each successful draw because memory may grow during rendering.

The draw call accepts up to one second of active frame time. It integrates the whole time in steps of at most 1/120 second before rendering. The page resets the timing baseline after returning from the background and submits one frame request at a time. The worker either presents on an offscreen canvas or transfers a frame buffer back to the page for Standard canvas.

Formation studio parks travel and retains a softly filtered space view. The Studio can render its transparent formation independently, and closing it resumes travel from the same camera. PNG capture reads the last rendered frame. MP4 capture advances a copy of the active scene with fixed frame timing, so the interactive camera can continue independently. Both captures composite the selected preview and visible interface at the opening framing when applicable.

Engine checks cover opaque space and transparent preview layouts, resolution, deterministic reseeding, route and angle settings, manual takeover, world-space placement, and isolation of video frames from the live camera. The timed sample measures projection and software rendering on the host running Node. Use `Tools/Check web browsers.mjs` for the staged site and `Tools/Check browser capture.mjs --release <directory>` to verify actual PNG and MP4 downloads on supported browsers.

# Formation studio

Open **Universe → Formation studio** in the installed app, Live PixShell, or on `o0space0o.app`. Travel pauses while the studio is visible. The softened space view remains visible through the transparent preview. Use **‹ Universe** or **Esc** to return. The preview timeline plays independently while travel is paused.

## Author and inspect

1. The studio opens with seven studies across spirals, barred spirals, ellipticals, globular clusters, and stellar photospheres. **Library → Presets** restores them. **Import** opens a `.deepfield` library or the `Inspection.json` from a saved baseline. The header shows a sentence-case formation name. **Identifier** edits the exact lowercase, hyphenated key used in files and by `--formations` commands.
2. Use **Shape** for structure and seed, **Light** for emission and material settings, and **Motion** for rotation, orbit, fades, and timeline. Use the page arrows when a section contains more parameters. The **Seed** arrows cycle through 16 seeds, and the seed field accepts a hexadecimal value.
3. Use **View** for camera distance, angles, and orbit framing. The layer selector isolates stars, gas, dust, or the skeleton where the selected formation supports them. **Bounds** shows its extent.
4. Use **Variants** to set the number of results and adjust shape, light, and motion variation independently. The source recipe and batch seed reproduce a particular batch.
5. **Export** saves the full editable library. **Place** brings the selected formation into the space view and pauses the journey for inspection. **Baseline** saves the rendered image, recipe, and inspection settings together. The installed app saves a folder. The website and Live PixShell download the files in a ZIP archive. Use **Ctrl+F8** for a PNG of the studio view or **Ctrl+F9** for an MP4 when the platform supports H.264 encoding. The video animates the formation if the preview timeline is playing. Set **Controls** in **Capture** to include the particle interface or export the scene by itself.

The current recipe revision uses separate seeded structure, density, and detail passes. Spirals build independent arm ridges, clustered star-forming regions, and dust associated with the arms. Stellar photospheres use an opaque sphere with temperature, limb darkening, granulation, and active regions. Earlier recipes keep their generator revision, and **Upgrade a copy** creates an editable study with the current generator. [Whirlpool Galaxy](https://science.nasa.gov/asset/hubble/out-of-this-whirl-the-whirlpool-galaxy-m51-and-companion-galaxy/) · [NGC 1300](https://science.nasa.gov/asset/hubble/spiral-galaxy-ngc-1300/) · [National Solar Observatory granulation](https://nso.edu/press-release/new-images-released-by-nsfs-inouye-solar-telescope/)

## Travel through a library

Select **Library → Use field** to travel through the open library. **Universe → Deep field → Import** also loads a saved field directly into the space view. A new field uses the current date and time to seed its starting arrangement and the regions that generate as you travel. **Return home** keeps the current seed. Find the seed in **Travel → Navigation** to replay a field. In the studio, open the **Universe** tab and select **New universe** to generate with the chosen seed.

## Generate from a terminal or agent

Build the Windows executable with `cargo build --locked --release -p pixshell`. The app and command line share the recipe validator and formation generator. Run the following from the PixShell checkout.

```powershell
& .\target\release\pixshell.exe --formations families | Out-Host
& .\target\release\pixshell.exe --formations library 'My field.deepfield'
& .\target\release\pixshell.exe --formations generate star quiet-star 0135b90288cb0ae1 Star.deepfield
& .\target\release\pixshell.exe --formations inspect Star.deepfield quiet-star | Out-Host
& .\target\release\pixshell.exe --formations variants Star.deepfield quiet-star 16 2930ab7c98e7a719 Variants.deepfield 0.6 0.8 0.3
& .\target\release\pixshell.exe --formations render Star.deepfield quiet-star 'Star review' 1920 1080 25 15 0 0.8
& .\target\release\pixshell.exe --formation-studio 'Star review\Inspection.json'
& .\target\release\pixshell.exe --universe-seed 0000000000000047 --deep-field 'My field.deepfield'
```

The last four render arguments are azimuth, elevation, time, and exposure. The output folder contains `Formation.png`, `Formation.deepfield`, and `Inspection.json`. To edit a recipe from an agent workflow, use `inspect` to read the JSON structure, edit a copy of the `.deepfield` file, then use `inspect` or `render` to check the edited data.

### Build and review a whole library

```powershell
& .\target\release\pixshell.exe --formations presets
& .\target\release\pixshell.exe --formations plan-example | Set-Content -Encoding ascii 'Field plan.json'
& .\target\release\pixshell.exe --formations author 'Field plan.json' 'Custom field.deepfield'
& .\target\release\pixshell.exe --formations review 'Custom field.deepfield' 'Field review'
& .\target\release\pixshell.exe --deep-field 'Custom field.deepfield'
```

The example plan generates 992 formations across five families. Edit its JSON to control the library name, hexadecimal seed, and groups. Each group has a unique ID, count, and either a named preset or a full recipe. Use `overrides` to set specific recipe values and `spread` to vary shape, light, and motion independently. Optional `ranges` constrain scale, arm count, pitch, arm width, asymmetry, dust density, stellar temperature, or cluster star count as supported by each family. Reusing the same plan and seed reproduces the authored library. Adjust the seed or a group to get a new study. The library format allows up to 32,768 recipes and 64 MiB per file.

Both `author` and `review` require a new destination. By default, `review` renders the first formation of each family at 1920 × 1080. Pass specific formation IDs after the folder to choose different studies. `Review.json` lists each image and inspection file. Import the `Inspection.json` from any study into Formation studio to inspect the same recipe and view settings, then open the full `.deepfield` through **Universe → Deep field → Import** to review it during travel.

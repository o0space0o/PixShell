# Formation studio

Open **Universe → Formation studio** in the installed app, Live PixShell, or in your browser. Travel pauses while the studio is visible. The softened space view remains visible through the transparent preview. Use **‹ Universe** or **Esc** to return. The preview timeline plays independently while travel is paused. [Open PixShell](https://o0space0o.app/)

## Author and inspect

The inspector shows up to four settings per page. If a tab offers more, use **Page ›** on Windows or the **Next settings page** arrow on the web. Under **Shape**, select **Formation** to cycle through the six generator families. Use **Catalog** to find a specific type within a family.

1. The studio opens with eight starter presets. **Library → Presets** restores the spiral, barred spiral, elliptical, globular cluster, three stellar photospheres, and gas and dust cloud. **Import** opens a `.deepfield` library or the `Inspection.json` from a saved baseline. **Identifier** edits the exact lowercase, hyphenated key used in files and by `--formations` commands.
2. Use **Shape** for structure and seed, **Light** for emission and material settings, and **Motion** for rotation, orbit, fades, and timeline. In the installed app, the first Motion page has spin, orbit period, radius, and direction. The second has axis ratio, tilt, heading, and phase. Set an axis ratio of 1 for a circle or a smaller value for an ellipse. Open **View → Orbit framing** and choose **Fixed camera** to watch the orbit during playback. The **Seed** arrows cycle through 16 seeds, and the seed field accepts a hexadecimal value.
3. Use **View** for camera distance, angles, and orbit framing. The layer selector isolates stars, gas, dust, or the skeleton where the selected formation supports them. **Bounds** shows its extent.
4. Use **Variants** to set the number of results and adjust shape, light, and motion variation independently. Keep **Light spread** at zero to preserve the authored colors and intensities. Increase it to vary the mix of old stars, young stars, and emission gas in spiral galaxies. Stellar photosphere color follows the temperature in **Shape**. The source recipe and batch seed reproduce a particular batch. Use **Open plan** on this tab to generate and inspect a library from a recipe plan, including one prepared by an agent.
5. **Export** saves the full editable library. **Place** brings the selected formation into the space view and pauses the journey for inspection. **Baseline** saves the rendered image, recipe, and inspection settings together. The installed app saves a folder. The website and Live PixShell download the files in a ZIP archive. Use **Ctrl+F8** for a PNG of the studio view or **Ctrl+F9** for an MP4 when the platform supports H.264 encoding. The video animates the formation if the preview timeline is playing. Set **Controls** in **Capture** to include the particle interface or export the scene by itself.

The generator uses separate seeded passes for shape, density, and fine detail. Spiral arms contain stellar associations, ionized gas around young stars, and absorbing dust lanes. Revision 4 gives elliptical galaxies a compact, near-ivory nucleus inside a warmer stellar envelope. **Dust extinction** controls their tilted, broken lanes. Globular clusters use an observed radial density law. Stellar photospheres use temperature, limb darkening, and convection at scales appropriate to each type. Cloud volumes account for emission and extinction, with distinct geometry for pillars, outflows, and layered shells. Earlier published recipes keep their generator revision. **Upgrade a copy** creates a separate editable study with the current generator. [Compare formations with telescope observations](Catalog.md#compare-rendered-studies-with-observations)

## Find a formation in the catalog

Open **Catalog**. Cycle **Category** and **Group** to narrow the results, or enter part of a name or ID in **Find type**. Use **‹ Type** and **Type ›** to step through the matches. **Add formation** puts a new seeded copy in your current library and selects it for editing. [All 112 types and the first 40 for flight review](Catalog.md)

For a gas and dust cloud, **Shape** controls the geometry, axis ratio, cavity radius, shell thickness, density structure, and physical radius. **Light** controls gas and cloud colors and intensities, and dust extinction. Use **View** to isolate **Gas** or **Dust** when inspecting the structure. Edit the seed to reproduce a particular variation.

## Travel through a library

Select **Library → Use field** to travel through the open library. **Universe → Deep field → Import** also loads a saved field directly into the space view. A new field uses the current date and time to seed its starting arrangement and the regions that generate as you travel. **Return home** keeps the current field seed. Find it in **Travel → Navigation** and use it with the same library to replay the layout from the Windows command line. In the studio, open the **Universe** tab and select **New universe** to generate the built-in catalog with the chosen seed.

## Generate from a terminal or agent

Build the Windows executable with `cargo build --locked --release -p pixshell`. The app and command line share the recipe validator and formation generator. Run the following from the PixShell checkout.

```powershell
& .\target\release\pixshell.exe --formations families | Out-Host
& .\target\release\pixshell.exe --formations catalog | Out-Host
& .\target\release\pixshell.exe --formations catalog-library 'First 40 formations.deepfield' first-flight
& .\target\release\pixshell.exe --formations catalog-library 'Full formation catalog.deepfield'
& .\target\release\pixshell.exe --formations library 'My field.deepfield'
& .\target\release\pixshell.exe --formations generate star quiet-star 0135b90288cb0ae1 Star.deepfield
& .\target\release\pixshell.exe --formations inspect Star.deepfield quiet-star | Out-Host
& .\target\release\pixshell.exe --formations variants Star.deepfield quiet-star 16 2930ab7c98e7a719 Variants.deepfield 0.6 0.8 0.3
& .\target\release\pixshell.exe --formations render Star.deepfield quiet-star 'Star review' 1920 1080 25 15 0 0.8
& .\target\release\pixshell.exe --formation-studio 'Star review\Inspection.json'
& .\target\release\pixshell.exe --universe-seed 0000000000000047 --deep-field 'My field.deepfield'
```

The last four render arguments are azimuth, elevation, time, and exposure. The output folder contains `Formation.png`, `Formation.deepfield`, and `Inspection.json`. To edit a recipe from an agent workflow, use `inspect` to read the JSON structure, edit a copy of the `.deepfield` file, then use `inspect` or `render` to check the edited data.

`catalog` prints names, IDs, categories, groups, and descriptions as JSON. `catalog-library` exports the 112 reference recipes by default. Add `first-flight` to export the fixed first 40 in review order. Use a new output filename. `library` exports the eight starter presets.

### Build and review a whole library

```powershell
& .\target\release\pixshell.exe --formations presets
& .\target\release\pixshell.exe --formations describe barred_spiral
& .\target\release\pixshell.exe --formations plan-example | Set-Content -Encoding ascii 'Field plan.json'
& .\target\release\pixshell.exe --formations validate-plan 'Field plan.json'
& .\target\release\pixshell.exe --formations author 'Field plan.json' 'Custom field.deepfield'
& .\target\release\pixshell.exe --formations review 'Custom field.deepfield' 'Field review'
& .\target\release\pixshell.exe --deep-field 'Custom field.deepfield'
```

The example plan generates 1,008 formations across six families. Edit its JSON to control the library name, hexadecimal seed, and groups. Give each group a unique ID and count, then choose a starter preset with `source.preset`, a catalog type with `source.catalog`, or a full recipe with `source.recipe`. For example, `"source": {"catalog": "helix-nebula"}` starts with the Helix Nebula study. Use `overrides` to set specific recipe values and `spread` to vary shape, light, and motion independently. Optional `ranges` constrain scale, arm count, pitch, arm width, asymmetry, dust density, stellar temperature, or cluster star count as supported by each family. Reusing the same plan and seed reproduces the authored library. Adjust the seed or a group to get a new study. The library format allows up to 32,768 recipes and 64 MiB per file.

For precise generation, run `describe` to get the editable settings for a family, their units, and a complete source recipe. In any group, use `variations` to assign a seeded range or choice to a setting. These rules apply after spreads and legacy ranges. Use `choices` for colors, switches, and arm equations. Use a single choice or equal range endpoints to fix a value. Positive ranges can use logarithmic sampling, which is useful when sizes or orbit periods span several orders of magnitude. Color components are linear RGB from 0 to 1. Plans use radians for orbital angles.

```json
"variations": {
  "shape.arms": {"range": [2, 5]},
  "appearance.gas_color": {"choices": [[0.98, 0.24, 0.43], [0.38, 0.72, 0.89]]},
  "motion.orbit_radius_light_years": {"range": [200, 4000], "scale": "logarithmic"},
  "motion.orbit_axis_ratio": {"range": [0.5, 0.9]},
  "motion.orbit_inclination_radians": {"range": [0.2, 1.0]},
  "motion.orbit_retrograde": {"choices": [true, false]}
}
```

An agent can translate a requested look or motion into a plan, run `validate-plan` to check the group settings and export size, then use `author` to produce the complete deep field file and `review` to render sample formations. To generate and inspect the same library inside PixShell, open the plan from **Formation studio → Variants**. Both routes use the same generator and recipe validation.

Both `author` and `review` require a new destination. By default, `review` renders the first formation of each family at 1920 × 1080. Pass specific formation IDs after the folder to choose different studies. `Review.json` lists each image and inspection file. Import the `Inspection.json` from any study into Formation studio to inspect the same recipe and view settings, then open the full `.deepfield` through **Universe → Deep field → Import** to review it during travel.

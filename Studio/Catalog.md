# Formation catalog

Open **Universe → Formation studio → Catalog**. Pick a **Category** and **Group**, or use **Find type** to search by name or ID. Browse the matches with **‹ Type** and **Type ›**, then choose **Add formation** to add an editable, seeded copy to your library. The eight starter presets remain available through **Library → Presets**. [Formation studio guide](README.md)

The catalog contains 112 procedural studies across six generator families. Their models use volume, shape, and appearance parameters inspired by astronomical classifications and observations. A named object such as the Cat’s Eye Nebula is a study of its characteristic structure. The shapes, distances, and colors are suitable for creative exploration. [SIMBAD object classification](https://simbad.cds.unistra.fr/Pages/guide/chF.htx)

| Catalog category | Types | What varies |
| --- | ---: | --- |
| Galaxies | 30 | Spiral winding and structure, central bars, and elliptical nuclei, stellar envelopes, and dust extinction |
| Star clusters | 12 | Stellar distribution across the Shapley–Sawyer globular concentration classes |
| Stars | 27 | Photospheric size, temperature, limb darkening, granulation, and activity |
| Nebulae and clouds | 43 | Three-dimensional gas and dust geometry, cavity, thickness, density, and material |

## First 40 for flight review

The first set covers six generator families and all twelve cloud geometries. In Studio, open **Catalog → Load first 40**, then choose **Library → Use field** to fly through it. The CLI can also export the same set with `pixshell --formations catalog-library "First 40 formations.deepfield" first-flight`. For the next review, choose another 40 catalog IDs and use them as `source.catalog` entries in an authoring plan. Review the resulting library in travel and inspect individual formations in Studio before extending the next set. [Build a library from a plan](README.md#build-and-review-a-whole-library)

The order below is the saved library order. Travel places the formations in 3D space according to the field seed.

1. Grand design spiral
2. SBc barred spiral
3. E0 elliptical
4. Globular concentration class I
5. G2 V star
6. Orion Nebula
7. Sa spiral
8. O5 V star
9. Eagle Nebula pillars
10. Rosette Nebula
11. Globular concentration class IV
12. Pleiades reflection nebula
13. Sc spiral
14. B5 V star
15. NGC 1999 reflection nebula
16. Flocculent spiral
17. A0 V star
18. Barnard 68 globule
19. Warped spiral
20. Globular concentration class VIII
21. Helix Nebula
22. Magellanic spiral
23. M6 V star
24. Ring Nebula
25. Anemic spiral
26. K0 giant
27. Butterfly Nebula
28. SBa barred spiral
29. Mira variable photosphere
30. Cat’s Eye Nebula
31. E7 elliptical
32. Globular concentration class XII
33. NGC 5189 planetary nebula
34. M2 red supergiant
35. Crab Nebula
36. Cygnus Loop
37. DA white dwarf
38. Tycho’s supernova remnant
39. Herbig–Haro 34
40. Mira bow shock

## Compare rendered studies with observations

Use the image pairs below as morphology references. Telescope images may combine filters and apply display colors to separate wavelengths. Compare the location of bright knots, dark lanes, and other features before using the image as a color reference. Webb infrared dust emission and visible-light dust extinction reveal different aspects of the same structures. [How Hubble maps color](https://science.nasa.gov/mission/hubble/science/science-behind-the-discoveries/wavelengths/) · [Hubble and Webb comparison of NGC 1365](https://science.nasa.gov/asset/webb/webb-and-hubbles-views-of-spiral-galaxy-ngc-1365/)

| Study | Observed image pair | What to check in PixShell |
| --- | --- | --- |
| Spiral galaxy | [Hubble M51, grand design](https://science.nasa.gov/mission/hubble/science/explore-the-night-sky/hubble-messier-catalog/messier-51/) · [Hubble M63, flocculent](https://science.nasa.gov/mission/hubble/science/explore-the-night-sky/hubble-messier-catalog/messier-63/) | Compare the long, connected ridges of the grand-design study with the short, interrupted segments of the flocculent study. Blue associations and isolated emission knots should follow the ridges at different scales. Dark lanes should interrupt the older disk locally. |
| Barred spiral | [Hubble and Webb NGC 1300](https://science.nasa.gov/asset/webb/webb-and-hubbles-views-of-spiral-galaxy-ngc-1300/) · [Hubble and Webb NGC 1365](https://science.nasa.gov/asset/webb/webb-and-hubbles-views-of-spiral-galaxy-ngc-1365/) | Pick out the compact nucleus and the elongated stellar bar. Arms should connect at the bar ends. Thin dust lanes should run through the bar into the disk, with local bends and differences between the two sides. |
| Elliptical galaxy | [Hubble M105](https://science.nasa.gov/mission/hubble/science/explore-the-night-sky/hubble-messier-catalog/messier-105/) · [Hubble M87, left panel](https://www.esa.int/ESA_Multimedia/Images/2023/04/The_Hubble_and_Keck_Telescopes_assemble_a_3D_view_of_a_giant_galaxy) | Compare the projected axis ratio at several brightness levels. Look for a resolved core, a continuous smooth falloff, and visible separation between the core and the outer envelope. Check a round and a flattened recipe at the same apparent major-axis size. |
| Globular cluster | [Hubble M75, crowded core](https://science.nasa.gov/missions/hubble/hubble-snaps-a-crowded-cluster/) · [Hubble Palomar 12, sparse population](https://apod.nasa.gov/apod/ap150219.html) | Compare core density and the drop in resolved star counts outwards. A dense core should grow from overlapping faint sources, with a sparse bright tail and visible individual sources toward the edges. At the same scale a loose cluster should remain visibly more open. |
| Dust pillars | [Hubble visible light and Webb near-infrared M16](https://science.nasa.gov/asset/webb/pillars-of-creation-hubble-and-webb-images-side-by-side/) · [Webb M16](https://science.nasa.gov/asset/webb/pillars-of-creation-nircam-image/) | Look for a common molecular ridge, columns of unequal height and width, dark cores, and stronger ionized emission along the exposed edges. Inspect dust and gas independently. |
| Reflection nebula | [Hubble dust near Merope](https://science.nasa.gov/asset/hubble/ghostly-reflections-in-the-pleiades/) · [Hubble and Herschel NGC 1999](https://www.esa.int/ESA_Multimedia/Images/2010/05/NGC_1999_Truly_a_hole_in_space) | Compare lit faces, layered striations, and dark patches. Merope illuminates a passing dust sheet. The dark opening observed in NGC 1999 is a cavity through the sheet. |
| Bipolar planetary nebula | [Hubble NGC 6302](https://science.nasa.gov/asset/hubble/ngc-6302-the-butterfly-nebula/) · [Hubble 2009–2020 NGC 6302 comparison](https://arxiv.org/abs/2105.13953) | Check for a dusty waist between uneven swept lobes, with arcs and streaks inside the lobes that follow the outflow. A second viewing angle should expose the depth of the waist. |
| Planetary nebula shells | [Hubble Cat’s Eye](https://science.nasa.gov/asset/hubble/cats-eye-nebula/) · [Webb Southern Ring](https://science.nasa.gov/asset/webb/southern-ring-nebula-nircam-image/) | Distinguish the bright inner ejecta from the fainter uneven outer shell. Changes in angle should reveal offsets and overlap between the three-dimensional shells. |
| Supernova shock front | [Hubble Cygnus Loop](https://science.nasa.gov/asset/hubble/cygnus-loop/) · [Chandra and Spitzer Tycho](https://science.nasa.gov/photojournal/vivid-view-of-tychos-supernova-remnant/) | Check the difference between Cygnus’s thin folded sheets and Tycho’s broad blast wave. A resolved sheet has spatially distinct shock and cooling regions. |
| Solar-like photosphere | [SDO/HMI full-disk continuum](https://science.nasa.gov/svs/sdohmi-continuum-full-disk-view-march-29-2010/) · [Inouye optical granulation and sunspots](https://nso.edu/press-release/new-images-released-by-nsfs-inouye-solar-telescope/) | Use the full disk for limb brightness and localized active regions. Use the close-up for irregular bright convection cells with dark seams. Fine cells should blend when the whole disk is small enough that the cells are below the display’s resolution. |
| Evolved cool photosphere | [VLTI/PIONIER π¹ Gruis reconstruction](https://www.eso.org/public/images/eso1741a/) · [ALMA Betelgeuse millimeter image](https://www.eso.org/public/images/potw1726a/) | Look for a few large, uneven cells with fine surface variation. π¹ Gruis gives an observed example where the cells span about a quarter of the disk diameter. The ALMA image samples a different atmospheric layer and guides large-scale asymmetry. |
| Hot stars and white dwarfs | [CHARA Altair interferometric reconstruction](https://websites.umich.edu/~monnier/Altair2007/altair2007.html) · [Hubble Sirius A and B](https://science.nasa.gov/asset/hubble/the-dog-star-sirius-and-its-tiny-companion/) | Use Altair as a reference for the effect of rapid rotation on one hot star. Use the Sirius B image to check compact-source appearance. Its disk is unresolved there, so the detailed white-dwarf surface in Studio remains a model based on radius and temperature. |

Use the photograph in the left half of the M87 comparison. Its right half is a reconstructed 3D illustration. The π¹ Gruis and Altair panels use interferometric measurements reconstructed into images. Treat artist illustrations and simulated images as context for geometry or lighting, and use measurements or images from observations for the comparison itself.

1. Select the catalog type and record the recipe ID, seed, camera angles, exposure, and frame size. Use **Baseline** or the CLI **render** command to save the PNG and inspection settings together. Use a matched apparent diameter and exposure for each before-and-after pair.
2. Compare the isolated view with a reference at a similar inclination and display scale. Inspect a second viewing angle, and use **Stars**, **Gas**, and **Dust** where available to locate the source of unwanted glow. For stars, compare the full disk and a surface crop. For globular clusters, compare the core and halo at the same projected radius.
3. Check at least three seeds, then view the same library during travel. Watch the change from an unresolved source to a resolved one at normal speed. Confirm that small sources stay sharp at their apparent size and that larger formations retain their own structure during the transition. Record images for each accepted study before beginning the next group.

The initial oblique spiral render showed evenly bright ribbons and a broad golden core. The first-flight solar Studio preview showed a uniform fine grain across most of the disk. Revision 3 separates inner dust lanes from the stellar ridges, adds independently seeded interrupted segments to strongly asymmetric spirals, and models granulation at different scales on dwarfs and evolved cool stars. The globular clusters use three-dimensional distributions derived from an empirical fit to observed projected star densities. [M51 arm detail](https://science.nasa.gov/asset/hubble/young-hot-stars-in-a-spiral-arm-of-the-whirlpool-galaxy-m51/) · [Feathered NGC 2775](https://science.nasa.gov/missions/hubble/hubble-spots-feathered-spiral/) · [King’s observations and density law](https://articles.adsabs.harvard.edu/pdf/1962AJ.....67..471K)

## Complete type index

Use the IDs below in an authoring plan or to search in Formation studio. Run `pixshell --formations catalog` to get the same metadata as JSON. Run `pixshell --formations catalog-library "Full formation catalog.deepfield"` to save a reference recipe for every listed type.

### Galaxies

The galaxy studies draw on standard spiral, barred spiral, and elliptical classifications. E-class recipes represent a range of projected ellipticities. [NASA galaxy types](https://science.nasa.gov/universe/galaxies/types/) · [Hubble galaxy classification](https://science.nasa.gov/asset/hubble/the-hubble-tuning-fork-classification-of-galaxies/)

#### Spiral galaxies

| Type | Catalog ID |
| --- | --- |
| Sa spiral | `spiral-sa` |
| Sab spiral | `spiral-sab` |
| Sb spiral | `spiral-sb` |
| Sbc spiral | `spiral-sbc` |
| Sc spiral | `spiral-sc` |
| Scd spiral | `spiral-scd` |
| Sd spiral | `spiral-sd` |
| Magellanic spiral | `magellanic-spiral` |
| Grand design spiral | `grand-design-spiral` |
| Multiarmed spiral | `multiarmed-spiral` |
| Flocculent spiral | `flocculent-spiral` |
| Lopsided spiral | `lopsided-spiral` |
| Warped spiral | `warped-spiral` |
| Anemic spiral | `anemic-spiral` |

#### Barred spiral galaxies

| Type | Catalog ID |
| --- | --- |
| SBa barred spiral | `barred-spiral-sba` |
| SBab barred spiral | `barred-spiral-sbab` |
| SBb barred spiral | `barred-spiral-sbb` |
| SBbc barred spiral | `barred-spiral-sbbc` |
| SBc barred spiral | `barred-spiral-sbc` |
| SBcd barred spiral | `barred-spiral-sbcd` |
| SBd barred spiral | `barred-spiral-sbd` |
| Magellanic barred spiral | `magellanic-barred-spiral` |

#### Elliptical galaxies

| Type | Catalog ID |
| --- | --- |
| E0 elliptical | `elliptical-e0` |
| E1 elliptical | `elliptical-e1` |
| E2 elliptical | `elliptical-e2` |
| E3 elliptical | `elliptical-e3` |
| E4 elliptical | `elliptical-e4` |
| E5 elliptical | `elliptical-e5` |
| E6 elliptical | `elliptical-e6` |
| E7 elliptical | `elliptical-e7` |

### Star clusters

Shapley and Sawyer’s classes range from highly concentrated cores to diffuse stellar populations. PixShell uses representative stellar profiles for each class. [Shapley and Sawyer’s classification](https://scixplorer.org/abs/1927BHarO.849...11S/abstract)

#### Globular concentration classes

| Type | Catalog ID |
| --- | --- |
| Globular concentration class I | `globular-class-i` |
| Globular concentration class II | `globular-class-ii` |
| Globular concentration class III | `globular-class-iii` |
| Globular concentration class IV | `globular-class-iv` |
| Globular concentration class V | `globular-class-v` |
| Globular concentration class VI | `globular-class-vi` |
| Globular concentration class VII | `globular-class-vii` |
| Globular concentration class VIII | `globular-class-viii` |
| Globular concentration class IX | `globular-class-ix` |
| Globular concentration class X | `globular-class-x` |
| Globular concentration class XI | `globular-class-xi` |
| Globular concentration class XII | `globular-class-xii` |

### Stars

Spectral and evolutionary studies use representative size, temperature, and visible surface properties. The Mira study shows a photosphere at one point in its cycle. [NASA stellar types](https://science.nasa.gov/universe/stars/types/) · [OpenStax stellar temperatures and radii](https://openstax.org/books/astronomy/pages/18-4-the-h-r-diagram)

#### Main-sequence stars

| Type | Catalog ID |
| --- | --- |
| O5 V star | `star-o5-v` |
| O9 V star | `star-o9-v` |
| B1 V star | `star-b1-v` |
| B5 V star | `star-b5-v` |
| A0 V star | `star-a0-v` |
| A5 V star | `star-a5-v` |
| F0 V star | `star-f0-v` |
| G2 V star | `star-g2-v` |
| K0 V star | `star-k0-v` |
| M1 V star | `star-m1-v` |
| M6 V star | `star-m6-v` |

#### Subgiants and giants

| Type | Catalog ID |
| --- | --- |
| F5 subgiant | `star-f5-iv` |
| G5 subgiant | `star-g5-iv` |
| K0 giant | `star-k0-iii` |
| K5 giant | `star-k5-iii` |
| M3 giant | `star-m3-iii` |
| Red clump giant | `red-clump-giant` |
| Mira variable photosphere | `mira-variable-photosphere` |

#### Supergiants

| Type | Catalog ID |
| --- | --- |
| B0 blue supergiant | `star-b0-ia` |
| A2 white supergiant | `star-a2-ia` |
| F8 yellow supergiant | `star-f8-ia` |
| K2 orange supergiant | `star-k2-iab` |
| M2 red supergiant | `star-m2-iab` |

#### White dwarfs

| Type | Catalog ID |
| --- | --- |
| Hot DA white dwarf | `white-dwarf-hot-da` |
| DA white dwarf | `white-dwarf-da` |
| Cool DA white dwarf | `white-dwarf-cool-da` |
| Cool DC white dwarf | `white-dwarf-cool-dc` |

### Nebulae and clouds

Planetary nebulae are shells and outflows produced near the ends of stars’ lives. The groups below also cover photoionized clouds, scattered starlight, dusty absorption, stellar outflows, and supernova remnants. [Hubble nebulae](https://science.nasa.gov/mission/hubble/science/universe-uncovered/hubble-nebulae/) · [NASA supernova remnants](https://imagine.gsfc.nasa.gov/science/objects/supernova_remnants.html) · [Hubble protostellar outflows](https://science.nasa.gov/asset/hubble/signatures-of-star-birth/)

#### Emission nebulae

| Type | Catalog ID |
| --- | --- |
| Orion Nebula | `orion-nebula` |
| Lagoon Nebula | `lagoon-nebula` |
| Eagle Nebula pillars | `eagle-pillars` |
| Carina Nebula | `carina-nebula` |
| Rosette Nebula | `rosette-nebula` |
| Heart Nebula | `heart-nebula` |
| North America Nebula | `north-america-nebula` |
| Tarantula Nebula | `tarantula-nebula` |
| N44 superbubble | `n44-superbubble` |

#### Reflection nebulae

| Type | Catalog ID |
| --- | --- |
| Pleiades reflection nebula | `pleiades-reflection-nebula` |
| Iris Nebula | `iris-nebula` |
| M78 reflection nebula | `m78-reflection-nebula` |
| NGC 1999 reflection nebula | `ngc-1999-reflection-nebula` |
| Witch Head Nebula | `witch-head-nebula` |

#### Dark molecular clouds

| Type | Catalog ID |
| --- | --- |
| Barnard 68 globule | `barnard-68-globule` |
| Horsehead Nebula | `horsehead-nebula` |
| Coalsack Nebula | `coalsack-nebula` |
| Pipe Nebula | `pipe-nebula` |
| Musca molecular filament | `musca-filament` |

#### Planetary nebulae

| Type | Catalog ID |
| --- | --- |
| Helix Nebula | `helix-nebula` |
| Ring Nebula | `ring-nebula` |
| Dumbbell Nebula | `dumbbell-nebula` |
| Hourglass Nebula | `hourglass-nebula-mycn18` |
| Butterfly Nebula | `butterfly-nebula-ngc6302` |
| Cat’s Eye Nebula | `cats-eye-nebula` |
| Necklace Nebula | `necklace-nebula` |
| Saturn Nebula | `saturn-nebula` |
| Blue Snowball Nebula | `blue-snowball-nebula` |
| Jewel Bug Nebula | `jewel-bug-nebula` |
| NGC 5189 planetary nebula | `ngc5189-planetary-nebula` |

#### Supernova remnants

| Type | Catalog ID |
| --- | --- |
| Crab Nebula | `crab-nebula-remnant` |
| Cygnus Loop | `cygnus-loop-remnant` |
| Cassiopeia A | `cassiopeia-a-remnant` |
| Tycho’s supernova remnant | `tycho-remnant` |
| Kepler’s supernova remnant | `kepler-remnant` |
| N132D supernova remnant | `n132d-remnant` |
| W49B supernova remnant | `w49b-remnant` |

#### Stellar winds and outflows

| Type | Catalog ID |
| --- | --- |
| Red Rectangle Nebula | `red-rectangle-nebula` |
| Herbig–Haro 34 | `herbig-haro-34` |
| Mira bow shock | `mira-bow-shock` |
| Homunculus Nebula | `homunculus-nebula` |
| Southern Crab Nebula | `southern-crab-nebula` |
| Crescent Nebula | `crescent-nebula-ngc6888` |

## Classes outside the selectable catalog

| Research area | Examples and modeling scope |
| --- | --- |
| Planetary bodies and small bodies | Rocky planets, super-Earths, Neptune-like planets, gas giants, dwarf planets, moons, asteroids, and comets would use surface, atmosphere, ring, or coma models. [NASA exoplanet types](https://science.nasa.gov/exoplanets/planet-types/) · [NASA Solar System facts](https://science.nasa.gov/solar-system/solar-system-facts/) |
| Compact objects and substellar bodies | Neutron stars, pulsars, and brown dwarfs require their own surface or atmospheric models. A pulsar wind nebula study such as the Crab represents the surrounding emission. [NASA stellar types](https://science.nasa.gov/universe/stars/types/) · [NASA universe glossary](https://science.nasa.gov/universe/glossary/) |
| Black holes and active nuclei | Stellar-mass, intermediate-mass, and supermassive black holes require their own light transport and surrounding material models. Primordial black holes are hypothetical. PixShell currently uses a close-pass light-bending effect in travel. [NASA black hole types](https://science.nasa.gov/universe/black-holes/types/) |
| Additional galaxy and cluster structures | Lenticular, irregular, and interacting galaxies, open star clusters, and galaxy clusters are further categories for independent authoring models. [NASA galaxy types](https://science.nasa.gov/universe/galaxies/types/) · [SIMBAD object classification](https://simbad.cds.unistra.fr/Pages/guide/chF.htx) |

"""Save an editable Blender snapshot of a newly generated PixShell universe."""

import argparse
import csv
from dataclasses import dataclass, field
import io
import math
from pathlib import Path
import subprocess
import sys

import bpy


SOURCE_FIELDS = [
    "layer", "x", "y", "z", "r", "g", "b", "sigma",
    "sigma_y", "axis_x", "axis_y", "axis_z", "surface", "detail",
]
LAYER_NAMES = {"Star": "Stars", "Galaxy": "Galaxies"}
SURFACE_NAMES = {
    1: "Elliptical galaxies",
    2: "Open spiral galaxies",
    3: "Irregular galaxies",
    4: "Edge-on galaxies",
}
SUBTYPE_NAMES = {
    1: ("Compact spheroids", "Classic spheroids", "Extended spheroids", "Boxy spheroids"),
    2: ("Open spirals", "Barred spirals", "Flocculent spirals", "One-sided spirals"),
    3: ("Clumpy irregulars", "Unequal companions", "Lopsided irregulars", "Tidal fans"),
    4: ("Narrow dust lanes", "Thick lenticular disks", "Warped disks", "Knotty disks"),
}
SURFACE_TYPES = {
    (family, index): name
    for family, names in SUBTYPE_NAMES.items()
    for index, name in enumerate(names)
}
RADIANCE_ATTRIBUTE = "Emitter radiance"
SIZE_ATTRIBUTE = "Emitter size"
PROFILE_ATTRIBUTE = "Emitter coordinates"
TEXTURE_PHASE_ATTRIBUTE = "Galaxy texture phase"
TEXTURE_STRENGTH_ATTRIBUTE = "Galaxy texture strength"
SURFACE_AXIS_ATTRIBUTE = "Galaxy major axis"
SURFACE_STYLE_ATTRIBUTE = "Galaxy surface parameters"
SURFACE_SEED_ATTRIBUTE = "Galaxy surface variation"
SURFACE_OPACITY_ATTRIBUTE = "Dust lane opacity"
RESOLUTION = (3840, 2160)
VERTICAL_FIELD_OF_VIEW = math.radians(60.0)
FOCAL_LENGTH = RESOLUTION[1] / (2.0 * math.tan(VERTICAL_FIELD_OF_VIEW / 2.0))


@dataclass
class CatalogLayer:
    positions: list = field(default_factory=list)
    colors: list = field(default_factory=list)
    sizes: list = field(default_factory=list)
    phases: list = field(default_factory=list)
    strengths: list = field(default_factory=list)
    axes: list = field(default_factory=list)
    styles: list = field(default_factory=list)
    seeds: list = field(default_factory=list)
    opacities: list = field(default_factory=list)


def read_catalog(pixshell):
    result = subprocess.run(
        [str(pixshell), "--export-scene", "--surfaces"],
        check=True,
        stdout=subprocess.PIPE,
        encoding="utf-8",
    )
    rows = csv.reader(io.StringIO(result.stdout), delimiter="\t")
    if next(rows, []) != SOURCE_FIELDS:
        raise ValueError("PixShell returned an unsupported emitter catalog header")

    layers = {key: CatalogLayer() for key in (*LAYER_NAMES, *SURFACE_TYPES)}
    for line, row in enumerate(rows, start=2):
        if len(row) != len(SOURCE_FIELDS) or row[0] not in ("Star", "Galaxy", "Surface"):
            raise ValueError(f"Invalid emitter catalog row {line}")
        kind = row[0]
        try:
            x, y, z, red, green, blue, sigma, minor, axis_x, axis_y, axis_z = map(float, row[1:12])
            surface = int(row[12])
            detail = float(row[13])
        except ValueError as error:
            raise ValueError(f"Invalid emitter number on catalog row {line}") from error
        distance = math.hypot(x, y, z)
        if not (
            math.isfinite(distance)
            and distance > 0
            and 0 < minor <= sigma < VERTICAL_FIELD_OF_VIEW / 2.0
            and 0.0 <= detail <= 1.0
            and all(math.isfinite(value) and value >= 0 for value in (red, green, blue))
        ):
            raise ValueError(f"Invalid position, radiance or size on catalog row {line}")

        # Compress radial distances for Blender's display precision. Using the
        # same mapping for all layers preserves direction and depth ordering.
        distance_units = 12.0 + 120.0 * math.log10(1.0 + distance / 10.0)
        factor = distance_units / distance
        position = (x * factor, z * factor, y * factor)
        major_size = distance_units * math.tan(3.0 * sigma)
        if kind == "Surface":
            morphology = surface & 7
            tangent_length = math.hypot(axis_x, axis_y, axis_z)
            alignment = axis_x * (x / distance) + axis_y * (y / distance) + axis_z * (z / distance)
            if not (
                0 < surface <= 0xFFFFFFFF
                and morphology in SURFACE_NAMES
                and math.isclose(tangent_length, 1.0, abs_tol=0.01)
                and abs(alignment) < 0.99
            ):
                raise ValueError(f"Invalid orientation or surface on catalog row {line}")
            subtype = (surface >> 28) & 3
            layer = layers[morphology, subtype]
            minor_size = distance_units * math.tan(3.0 * minor)
            layer.sizes.extend((major_size, minor_size, 1.0))
            layer.axes.extend((axis_x, axis_z, axis_y))
            hand = 1.0 if surface & 0x10000 == 0 else -1.0
            concentration = 10.0 + ((surface >> 22) & 63) * (11.0 / 64.0)
            layer.styles.extend((detail, minor * FOCAL_LENGTH, concentration))
            phase = ((surface >> 3) & 255) * (math.tau / 256.0)
            twist = 0.90 + ((surface >> 11) & 31) * (0.75 / 32.0)
            layer.seeds.extend((surface / 2_097_152.0, phase, hand * twist))
            if morphology == 4:
                layer.opacities.append(0.34 + ((surface >> 17) & 31) * (0.33 / 32.0))
        else:
            if surface != 0 or minor != sigma or (axis_x, axis_y, axis_z, detail) != (0.0,) * 4:
                raise ValueError(f"Unexpected surface for {kind} emitter on catalog row {line}")
            layer = layers[kind]
            layer.sizes.append(major_size)
        layer.positions.append(position)
        layer.colors.extend((red, green, blue, 1.0))
        if kind == "Galaxy":
            # A local 4D slice makes neighboring emitters vary without tiling.
            phase_bits = (hash((x, y, z)) >> 16) & 0xFFFFFF
            layer.phases.append(phase_bits / 8192.0)
            # Keep subpixel sources smooth and reveal texture at resolved sizes.
            resolution = min(1.0, max(0.0, (sigma * FOCAL_LENGTH - 1.6) / 3.2))
            layer.strengths.append(resolution * resolution * (3.0 - 2.0 * resolution))

    if not all(layers[key].positions for key in LAYER_NAMES):
        raise ValueError("The PixShell catalog must contain stars and galaxies")
    return layers


def add_node(tree, identifier, label, x, y):
    node = tree.nodes.new(identifier)
    node.label = label
    node.location = (x, y)
    return node


def add_galaxy_texture(tree, coordinates, profile):
    phase = add_node(tree, "ShaderNodeAttribute", "Galaxy texture phase", -1060, -315)
    phase.attribute_type = "INSTANCER"
    phase.attribute_name = TEXTURE_PHASE_ATTRIBUTE
    clouds = add_node(tree, "ShaderNodeTexNoise", "Star-forming regions", -820, -315)
    clouds.noise_dimensions = "4D"
    clouds.inputs["Scale"].default_value = 2.6
    clouds.inputs["Detail"].default_value = 1.8
    clouds.inputs["Roughness"].default_value = 0.6
    clouds.inputs["Distortion"].default_value = 0.24
    tree.links.new(coordinates, clouds.inputs["Vector"])
    tree.links.new(phase.outputs["Fac"], clouds.inputs["W"])

    contrast = add_node(tree, "ShaderNodeMath", "Center the emission modulation", -580, -300)
    contrast.operation = "MULTIPLY_ADD"
    contrast.inputs[1].default_value = 1.9
    contrast.inputs[2].default_value = -0.95
    tree.links.new(clouds.outputs["Fac"], contrast.inputs[0])

    strength = add_node(tree, "ShaderNodeAttribute", "Strength at resolved sizes", -580, -565)
    strength.attribute_type = "INSTANCER"
    strength.attribute_name = TEXTURE_STRENGTH_ATTRIBUTE
    modulation = add_node(tree, "ShaderNodeMath", "Keep unresolved exposure smooth", -355, -300)
    modulation.operation = "MULTIPLY_ADD"
    tree.links.new(contrast.outputs[0], modulation.inputs[0])
    tree.links.new(strength.outputs["Fac"], modulation.inputs[1])
    modulation.inputs[2].default_value = 1.0
    light = add_node(tree, "ShaderNodeMath", "Texture the galaxy light", -145, -280)
    light.operation = "MULTIPLY"
    tree.links.new(profile, light.inputs[0])
    tree.links.new(modulation.outputs[0], light.inputs[1])
    return light.outputs[0]


def add_surface_color(tree, coordinate, gaussian, radiance, morphology, subtype):
    rows = {}

    def node(identifier, label, column):
        row = rows.get(column, 0)
        rows[column] = row + 1
        return add_node(tree, identifier, label, -1040 + 225 * column, -600 - 205 * row)

    def connect(inputs, *values):
        for socket, value in zip(inputs, values):
            if isinstance(value, (float, int, tuple)):
                socket.default_value = value
            else:
                tree.links.new(value, socket)

    def scalar(operation, label, column, *values):
        math_node = node("ShaderNodeMath", label, column)
        math_node.operation = operation
        connect(math_node.inputs, *values)
        return math_node.outputs[0]

    def vector(operation, label, column, left, right):
        math_node = node("ShaderNodeVectorMath", label, column)
        math_node.operation = operation
        connect([math_node.inputs[0], math_node.inputs["Scale" if operation == "SCALE" else 1]], left, right)
        return math_node.outputs["Value" if operation == "DOT_PRODUCT" else "Vector"]

    def unpack_attribute(name, label):
        attribute = node("ShaderNodeAttribute", label, 0)
        attribute.attribute_type = "INSTANCER"
        attribute.attribute_name = name
        separate = node("ShaderNodeSeparateXYZ", label, 1)
        connect(separate.inputs, attribute.outputs["Vector"])
        return tuple(separate.outputs)

    def falloff(value, rate, label, column):
        exponent = scalar("MULTIPLY", f"{label} exponent", column, value, rate)
        return scalar("EXPONENT", label, column + 1, exponent)

    def smoothstep(value, low, high, label, column):
        window = node("ShaderNodeMapRange", label, column)
        window.clamp = True
        window.interpolation_type = "SMOOTHSTEP"
        connect([window.inputs["Value"], window.inputs["From Min"], window.inputs["From Max"]], value, low, high)
        return window.outputs["Result"]

    def noise(point, phase, scale, label):
        texture = node("ShaderNodeTexNoise", label, 3)
        texture.noise_dimensions = "4D"
        connect([texture.inputs["Vector"], texture.inputs["W"]], point, phase)
        texture.inputs["Scale"].default_value = scale
        texture.inputs["Detail"].default_value = 0.0
        return texture.outputs["Fac"]

    # Geometry is ±3 sigma. Flip the second axis to match PixShell pixels.
    point = vector("MULTIPLY", "Galaxy coordinates at ±3 sigma", 1, coordinate, (3.0, -3.0, 0.0))
    components = node("ShaderNodeSeparateXYZ", "Projected major and minor axes", 2)
    connect(components.inputs, point)
    x, y = components.outputs["X"], components.outputs["Y"]
    radius_squared = vector("DOT_PRODUCT", "Squared radius", 2, point, point)
    radius = scalar("SQRT", "Disk radius", 3, radius_squared)
    detail, minor_pixels, concentration = unpack_attribute(
        SURFACE_STYLE_ATTRIBUTE, "Surface detail, width and concentration"
    )
    noise_phase, arm_phase, signed_twist = unpack_attribute(SURFACE_SEED_ATTRIBUTE, "Per-galaxy variation")
    hand = scalar("SIGN", "Handedness of the galaxy", 2, signed_twist)
    coarse = noise(point, noise_phase, 3.0, "Clouds and gas lanes")
    fine_phase = scalar("ADD", "Independent fine structure", 2, noise_phase, 43.1)
    fine = noise(point, fine_phase, 7.0, "Small star-forming regions")
    coarse_weight = smoothstep(minor_pixels, 0.75, 2.65, "Resolve broad structure", 2)
    fine_weight = smoothstep(minor_pixels, 1.9, 5.2, "Resolve fine structure", 2)
    coarse = scalar("SUBTRACT", "Center the cloud field", 4, coarse, 0.5)
    coarse = scalar("MULTIPLY_ADD", "Suppress unresolved cloud detail", 5, coarse, coarse_weight, 0.5)
    coarse_centered = scalar("MULTIPLY_ADD", "Center cloud contrast", 4, coarse, 0.65, -0.325)
    fine_centered = scalar("MULTIPLY_ADD", "Center knot contrast", 4, fine, 0.55, -0.275)
    mottle = scalar("ADD", "Broad texture strength", 5, coarse_centered, 1.0)
    mottle = scalar("MULTIPLY_ADD", "Combined galaxy texture", 6, fine_centered, fine_weight, mottle)
    skew = scalar("MULTIPLY", "Galaxy asymmetry", 3, hand, x)
    skew = scalar("MAXIMUM", "Lower bound of asymmetry", 4, skew, -1.0)
    skew = scalar("MINIMUM", "Limit asymmetry", 4, skew, 1.0)
    skew = scalar("MULTIPLY_ADD", "Asymmetric brightness", 5, skew, 0.36, 1.0)
    disk = falloff(radius, -1.63, "Exponential disk", 4)
    fade = smoothstep(radius, 1.8, 3.0, "Feather the faint disk edge", 4)
    rim = scalar("SUBTRACT", "Disk support", 5, 1.0, fade)
    disk = scalar("MULTIPLY", "Bounded stellar disk", 6, disk, rim)
    disk_skew = scalar("MULTIPLY", "Asymmetric disk", 7, disk, skew)
    mottled_disk = scalar("MULTIPLY", "Resolve the stellar disk", 8, disk_skew, mottle)
    knots = None

    if morphology == 1:
        nucleus = 0.90
        if subtype == 0:
            compact = falloff(radius_squared, -0.9, "Compact elliptical envelope", 4)
            envelope = scalar("MULTIPLY", "Compact stellar envelope", 6, compact, 0.44)
        elif subtype == 1:
            envelope = 0.72
        elif subtype == 2:
            envelope = scalar("MULTIPLY_ADD", "Extended stellar envelope", 6, radius, 0.22, 0.79)
        else:
            horizontal = scalar("ABSOLUTE", "Major-axis envelope", 3, x)
            vertical = scalar("ABSOLUTE", "Minor-axis envelope", 3, y)
            corner = scalar("MINIMUM", "Squarer profile corners", 4, horizontal, vertical)
            envelope = scalar("MULTIPLY_ADD", "Boxy stellar envelope", 6, corner, 0.28, 0.66)
        body = scalar("MULTIPLY", "Elliptical stellar body", 9, mottled_disk, envelope)
    elif morphology == 2:
        nucleus = 0.88
        denominator = scalar("MULTIPLY_ADD", "Radial winding", 4, radius, 0.32, 1.0)
        bend = scalar("DIVIDE", "Curvature of the open arms", 5, radius, denominator)
        bend = scalar("MULTIPLY", "Arm curvature", 6, bend, signed_twist)
        bend = scalar("MULTIPLY_ADD", "Twisted arm phase", 7, bend, 2.0, arm_phase)
        theta = scalar("ARCTAN2", "Polar angle of the disk", 3, y, x)
        theta = scalar("MULTIPLY", "Two spiral arms", 4, theta, 2.0)
        angle = scalar("SUBTRACT", "Angle relative to an arm", 8, theta, bend)
        angular = scalar("COSINE", "Spiral ridges", 9, angle)
        angular_floor = scalar("MAXIMUM", "Limit ridge strength near the center", 4, radius_squared, 0.06)
        angular_scale = scalar("DIVIDE", "Reduce ridges at the nucleus", 5, radius_squared, angular_floor)
        angular = scalar("MULTIPLY", "Resolve the ridges around the nucleus", 9, angular, angular_scale)
        ridge = scalar("MULTIPLY_ADD", "Arm contrast", 10, angular, 0.5, 0.5)
        ridge = scalar("POWER", "Narrow spiral ridges", 11, ridge, 3.0)
        start = smoothstep(radius, 0.0, 1.0 / 1.8, "Open arms outside the nucleus", 6)
        arms = scalar("MULTIPLY", "Short spiral arms", 12, ridge, start)
        arms = scalar("MULTIPLY", "Asymmetric arms", 13, arms, skew)
        if subtype == 2:
            fragments = scalar("MULTIPLY", "Fragmented spiral arms", 6, coarse, coarse)
            fragments = scalar("MULTIPLY_ADD", "Envelope of the fragments", 7, fragments, 1.54, 0.33)
            detail_field = scalar("SUBTRACT", "Center small arm fragments", 5, fine, 0.5)
            fragments = scalar("MULTIPLY_ADD", "Flocculent arm pattern", 8, detail_field, fine_weight, fragments)
            arms = scalar("MULTIPLY", "Break the arms into patches", 13, arms, fragments)
        elif subtype == 3:
            side = scalar("MULTIPLY", "Stronger side of the galaxy", 4, x, hand)
            preference = smoothstep(side, -0.52 / 0.74, 0.48 / 0.74, "Favor one spiral arm", 5)
            preference = scalar("MULTIPLY_ADD", "Unequal arm brightness", 6, preference, 0.78, 0.43)
            arms = scalar("MULTIPLY", "One-sided arms", 13, arms, preference)
        structure = scalar("MULTIPLY_ADD", "Arm and inter-arm light", 14, arms, 1.02, 0.19)
        leading_side = scalar("SUBTRACT", "Leading side of each arm", 10, angular, 0.26)
        lane = scalar("ABSOLUTE", "Distance from the spiral dust lane", 11, leading_side)
        lane = scalar("SUBTRACT", "Peak lane density", 12, 0.44, lane)
        lane = scalar("MAXIMUM", "Dust within the spiral lane only", 13, lane, 0.0)
        bulge_clearance = smoothstep(radius, 0.0, 1.0, "Clear central bulge", 5)
        lane = scalar("MULTIPLY", "Reduce obscuration at the center", 14, lane, bulge_clearance)
        transmission = scalar("MULTIPLY_ADD", "Spiral lane transmission", 15, lane, -0.93, 1.0)
        disk_light = scalar("MULTIPLY", "Textured disk behind the dust", 15, disk, mottle)
        disk_light = scalar("MULTIPLY", "Partly obscured stellar disk", 16, disk_light, transmission)
        body = scalar("MULTIPLY", "Spiral stellar body", 17, disk_light, structure)
        knots = scalar("MULTIPLY", "Young stars along the arms", 14, arms, disk)
        resolved_knots = scalar("MULTIPLY_ADD", "Strength of the resolved knot groups", 14, coarse_weight, 0.70, 0.30)
        knots = scalar("MULTIPLY", "Partly resolved star-forming groups", 15, knots, resolved_knots)
        knots = scalar("MULTIPLY", "Spiral knot luminosity", 16, knots, 1.6)
    elif morphology == 4:
        nucleus = 0.96
        lane = scalar("MULTIPLY_ADD", "Uneven dust lane", 4, coarse, 0.26, -0.13)
        lane = scalar("MULTIPLY_ADD", "Offset the foreground dust", 5, hand, 0.14, lane)
        if subtype == 2:
            disk_side = scalar("ABSOLUTE", "Distance along the warped disk", 3, x)
            displacement = scalar("MULTIPLY", "Bend the disk away from its center", 4, x, disk_side)
            displacement = scalar("MULTIPLY", "Handed disk warp", 5, displacement, hand)
            lane = scalar("MULTIPLY_ADD", "Warped dust lane", 6, displacement, 0.22, lane)
        elif subtype == 3:
            region = scalar("MULTIPLY_ADD", "Displacement in the active regions", 4, coarse, 0.28, -0.14)
            lane = scalar("MULTIPLY_ADD", "Patchy dust lane", 6, region, hand, lane)
            knots = scalar("MULTIPLY", "Young stars in the inclined disk", 7, coarse, disk)
            knots = scalar("MULTIPLY", "Inclined knot luminosity", 8, knots, 0.68)
        lane = scalar("SUBTRACT", "Distance from the dust lane", 6, y, lane)
        lane = scalar("ABSOLUTE", "Width of the dust lane", 7, lane)
        density = scalar("MULTIPLY_ADD", "Peak lane density", 8, lane, -3.5, 1.0)
        density = scalar("MAXIMUM", "Dust within the lane only", 9, density, 0.0)
        density = scalar("MULTIPLY", "Dust optical depth", 10, density, density)
        bulge_clearance = smoothstep(radius, 0.0, 1.0, "Leave the bright nucleus visible", 4)
        density = scalar("MULTIPLY", "Foreground dust column", 11, density, bulge_clearance)
        opacity = node("ShaderNodeAttribute", "Galaxy-specific dust opacity", 10)
        opacity.attribute_type = "INSTANCER"
        opacity.attribute_name = SURFACE_OPACITY_ATTRIBUTE
        absorbed = scalar("MULTIPLY", "Light absorbed by the dust", 12, density, opacity.outputs["Fac"])
        transmission = scalar("SUBTRACT", "Dark lane transmission", 13, 1.0, absorbed)
        body = scalar("MULTIPLY", "Edge-on disk with dust", 13, mottled_disk, transmission)
        body = scalar("MULTIPLY", "Edge-on stellar body", 14, body, 0.70)
    else:
        nucleus = 0.82 if subtype == 1 else 0.62
        patches = scalar("MULTIPLY", "Asymmetric star-forming patches", 5, coarse, coarse)
        resolved_fine = scalar("MULTIPLY", "Resolve small knot groups", 4, fine, fine_weight)
        spread = scalar("MULTIPLY_ADD", "Substructure of the star-forming patches", 5, resolved_fine, 0.38, 1.0)
        patches = scalar("MULTIPLY", "Fractured light in an irregular galaxy", 6, patches, spread)
        uneven = scalar("MULTIPLY_ADD", "Nonuniform stellar density", 7, patches, 0.72, 0.29)
        if subtype in (2, 3):
            if subtype == 2:
                axis, bounds, contrast, background = x, (-0.50, 0.50), 0.84, 0.51
            else:
                axis = scalar("MULTIPLY_ADD", "Tidal direction", 3, y, 0.44, x)
                bounds, contrast, background = (-0.52, 0.48), 0.72, 0.49
            side = scalar("MULTIPLY", "Distorted side of the galaxy", 4, hand, axis)
            bias = smoothstep(side, *bounds, "One-sided stellar extent", 5)
            outline = scalar("MULTIPLY_ADD", "Tidal outline", 7, bias, contrast, background)
            uneven = scalar("MULTIPLY", "Asymmetric stellar density", 9, uneven, outline)
        body = scalar("MULTIPLY", "Irregular stellar body", 9, disk_skew, uneven)
        knots = scalar("MULTIPLY", "Star-forming knots", 8, disk, patches)
        knots = scalar("MULTIPLY", "Resolve clumps in the irregular galaxy", 9, knots, coarse_weight)
        knots = scalar("MULTIPLY", "Irregular knot luminosity", 10, knots, 1.35)
        if subtype == 1:
            companion_x = scalar("MULTIPLY_ADD", "Companion offset along the disk", 3, hand, -0.82, x)
            companion_y = scalar("MULTIPLY_ADD", "Companion offset across the disk", 3, hand, 0.31, y)
            companion_xx = scalar("MULTIPLY", "Companion major profile", 4, companion_x, companion_x)
            companion_yy = scalar("MULTIPLY", "Companion minor profile", 4, companion_y, companion_y)
            separation = scalar("ADD", "Distance to the companion core", 5, companion_xx, companion_yy)
            companion = falloff(separation, -7.4, "Unequal companion core", 6)
            companion = scalar("MULTIPLY", "Companion luminosity", 8, companion, 0.43)
            body = scalar("ADD", "Pair of unequal galaxies", 10, body, companion)
            knots = scalar("MULTIPLY_ADD", "Light in the companion’s star-forming regions", 11, companion, 1.5, knots)

    core_radius = radius_squared
    if subtype == 1 and morphology in (2, 4):
        bar_x = scalar("MULTIPLY", "Squared major-axis radius", 3, x, x)
        bar_y = scalar("MULTIPLY", "Squared minor-axis radius", 3, y, y)
        bar_y = scalar("MULTIPLY", "Narrow core profile", 4, bar_y, 1.33)
        core_radius = scalar("MULTIPLY_ADD", "Elongated central bar", 5, bar_x, 0.39, bar_y)
    core_rate = scalar("MULTIPLY", "Negative nuclear concentration", 3, concentration, -1.0)
    bulge = falloff(core_radius, core_rate, "Compact stellar nucleus", 4)
    bulge = scalar("MULTIPLY", "Nuclear luminosity", 5, bulge, nucleus)
    bulge_color = vector("SCALE", "Warmer evolved stellar nucleus", 16, (1.08, 1.0, 0.86), bulge)
    body_color = vector("SCALE", "Stellar body spectrum", 16, (0.90, 0.97, 1.11), body)
    color = vector("ADD", "Complementary bulge and disk", 17, bulge_color, body_color)
    if knots is not None:
        knot_color = vector("SCALE", "Blue and pink star-forming regions", 16, (0.16, 0.09, 0.24), knots)
        color = vector("ADD", "Disk and star-forming complexes", 18, color, knot_color)
    color = vector("SCALE", "Galaxy detail at resolved scales", 19, color, detail)
    base = scalar("SUBTRACT", "Contribution of unresolved light", 18, 1.0, detail)
    base = scalar("MULTIPLY", "Smooth underlying exposure", 19, gaussian, base)
    color = vector("ADD", "Preserve the unresolved light profile", 20, color, base)
    return vector("MULTIPLY", "Apply the catalog’s galaxy radiance", 21, color, radiance)


def create_emission_material(name, textured=False, surface_type=None):
    material = bpy.data.materials.new(name)
    material.cycles.emission_sampling = "NONE"
    tree = material.node_tree
    tree.nodes.clear()

    radiance = add_node(tree, "ShaderNodeAttribute", "Emitter radiance", -820, 220)
    radiance.attribute_type = "INSTANCER"
    radiance.attribute_name = RADIANCE_ATTRIBUTE
    coordinates = add_node(tree, "ShaderNodeAttribute", "Local profile coordinates", -1060, -50)
    coordinates.attribute_name = PROFILE_ATTRIBUTE
    squared_radius = add_node(tree, "ShaderNodeVectorMath", "Squared profile distance", -820, -50)
    squared_radius.operation = "DOT_PRODUCT"
    tree.links.new(coordinates.outputs["Vector"], squared_radius.inputs[0])
    tree.links.new(coordinates.outputs["Vector"], squared_radius.inputs[1])
    exponent = add_node(tree, "ShaderNodeMath", "Three-sigma support", -600, -50)
    exponent.operation = "MULTIPLY"
    exponent.inputs[1].default_value = -4.5
    tree.links.new(squared_radius.outputs["Value"], exponent.inputs[0])
    profile = add_node(tree, "ShaderNodeMath", "Gaussian falloff", -390, -50)
    profile.operation = "EXPONENT"
    tree.links.new(exponent.outputs[0], profile.inputs[0])
    light = profile.outputs[0]
    if textured:
        light = add_galaxy_texture(tree, coordinates.outputs["Vector"], light)

    emission = add_node(tree, "ShaderNodeEmission", "Emit exposure light", -160, 180)
    color = radiance.outputs["Color"]
    if surface_type is not None:
        color = add_surface_color(tree, coordinates.outputs["Vector"], light, color, *surface_type)
    else:
        tree.links.new(light, emission.inputs["Strength"])
    tree.links.new(color, emission.inputs["Color"])
    transparent = add_node(tree, "ShaderNodeBsdfTransparent", "Pass background light", -160, -50)
    additive = add_node(tree, "ShaderNodeAddShader", "Accumulate light along the camera ray", 50, 180)
    tree.links.new(emission.outputs[0], additive.inputs[0])
    tree.links.new(transparent.outputs[0], additive.inputs[1])
    output = add_node(tree, "ShaderNodeOutputMaterial", name, 260, 180)
    tree.links.new(additive.outputs[0], output.inputs["Surface"])
    return material


def create_emitter_geometry(material, camera, oriented=False):
    tree = bpy.data.node_groups.new(f"Project {material.name}", "GeometryNodeTree")
    tree.interface.new_socket(name="Emitter positions", in_out="INPUT", socket_type="NodeSocketGeometry")
    tree.interface.new_socket(name="Light profiles", in_out="OUTPUT", socket_type="NodeSocketGeometry")

    source = add_node(tree, "NodeGroupInput", "Catalog points", -1030, 360)
    position = add_node(tree, "GeometryNodeInputPosition", "Emitter position", -1030, -160)
    camera_info = add_node(tree, "GeometryNodeObjectInfo", "Viewpoint", -1030, 80)
    camera_info.transform_space = "RELATIVE"
    camera_info.inputs["Object"].default_value = camera
    toward_view = add_node(tree, "ShaderNodeVectorMath", "Viewpoint minus emitter", -810, 85)
    toward_view.operation = "SUBTRACT"
    tree.links.new(camera_info.outputs["Location"], toward_view.inputs[0])
    tree.links.new(position.outputs["Position"], toward_view.inputs[1])
    aim = add_node(tree, "FunctionNodeAlignRotationToVector", "Orient each profile toward the camera", -585, 85)
    aim.axis = "Z"
    tree.links.new(toward_view.outputs["Vector"], aim.inputs["Vector"])
    rotation = aim.outputs["Rotation"]
    if oriented:
        tangent = add_node(tree, "GeometryNodeInputNamedAttribute", "Galaxy’s major axis", -580, 600)
        tangent.data_type = "FLOAT_VECTOR"
        tangent.inputs["Name"].default_value = SURFACE_AXIS_ATTRIBUTE
        orient = add_node(tree, "FunctionNodeAlignRotationToVector", "Align around the sightline", -330, 90)
        orient.axis = "X"
        orient.pivot_axis = "Z"
        tree.links.new(rotation, orient.inputs["Rotation"])
        tree.links.new(tangent.outputs["Attribute"], orient.inputs["Vector"])
        rotation = orient.outputs["Rotation"]

    size = add_node(tree, "GeometryNodeInputNamedAttribute", "Profile radius", -580, 355)
    size.data_type = "FLOAT_VECTOR" if oriented else "FLOAT"
    size.inputs["Name"].default_value = SIZE_ATTRIBUTE

    quad = add_node(tree, "GeometryNodeMeshGrid", "Profile geometry", -1030, -360)
    quad.inputs["Size X"].default_value = 2.0
    quad.inputs["Size Y"].default_value = 2.0
    quad.inputs["Vertices X"].default_value = 2
    quad.inputs["Vertices Y"].default_value = 2
    profile = add_node(tree, "GeometryNodeStoreNamedAttribute", "Store local coordinates", -800, -360)
    profile.data_type = "FLOAT_VECTOR"
    profile.domain = "POINT"
    profile.inputs["Name"].default_value = PROFILE_ATTRIBUTE
    tree.links.new(quad.outputs["Mesh"], profile.inputs["Geometry"])
    tree.links.new(position.outputs["Position"], profile.inputs["Value"])
    surface = add_node(tree, "GeometryNodeSetMaterial", "Assign emission material", -580, -360)
    surface.inputs["Material"].default_value = material
    tree.links.new(profile.outputs["Geometry"], surface.inputs["Geometry"])

    instances = add_node(tree, "GeometryNodeInstanceOnPoints", "Instance one light profile per emitter", -40, 365)
    tree.links.new(source.outputs["Emitter positions"], instances.inputs["Points"])
    tree.links.new(surface.outputs["Geometry"], instances.inputs["Instance"])
    tree.links.new(rotation, instances.inputs["Rotation"])
    tree.links.new(size.outputs["Attribute"], instances.inputs["Scale"])
    output = add_node(tree, "NodeGroupOutput", "Layer emission", 200, 365)
    tree.links.new(instances.outputs["Instances"], output.inputs["Light profiles"])
    return tree


def create_layer(collection, name, emitters, geometry):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(emitters.positions, [], [])
    radiance = mesh.color_attributes.new(name=RADIANCE_ATTRIBUTE, type="FLOAT_COLOR", domain="POINT")
    radiance.data.foreach_set("color", emitters.colors)
    if emitters.axes:
        for attribute, values in (
            (SIZE_ATTRIBUTE, emitters.sizes),
            (SURFACE_AXIS_ATTRIBUTE, emitters.axes),
            (SURFACE_STYLE_ATTRIBUTE, emitters.styles),
            (SURFACE_SEED_ATTRIBUTE, emitters.seeds),
        ):
            target = mesh.attributes.new(name=attribute, type="FLOAT_VECTOR", domain="POINT")
            target.data.foreach_set("vector", values)
    else:
        size = mesh.attributes.new(name=SIZE_ATTRIBUTE, type="FLOAT", domain="POINT")
        size.data.foreach_set("value", emitters.sizes)
    if emitters.phases:
        phase = mesh.attributes.new(name=TEXTURE_PHASE_ATTRIBUTE, type="FLOAT", domain="POINT")
        phase.data.foreach_set("value", emitters.phases)
        strength = mesh.attributes.new(name=TEXTURE_STRENGTH_ATTRIBUTE, type="FLOAT", domain="POINT")
        strength.data.foreach_set("value", emitters.strengths)
    if emitters.opacities:
        opacity = mesh.attributes.new(name=SURFACE_OPACITY_ATTRIBUTE, type="FLOAT", domain="POINT")
        opacity.data.foreach_set("value", emitters.opacities)

    layer = bpy.data.objects.new(name, mesh)
    collection.objects.link(layer)
    modifier = layer.modifiers.new("Emission profiles", "NODES")
    modifier.node_group = geometry
    layer["Emitter count"] = len(emitters.positions)
    return layer


def create_camera(scene):
    data = bpy.data.cameras.new("Deep field viewpoint")
    data.sensor_fit = "VERTICAL"
    data.angle_y = VERTICAL_FIELD_OF_VIEW
    data.clip_start = 0.1
    data.clip_end = 10_000.0
    camera = bpy.data.objects.new(data.name, data)
    scene.collection.objects.link(camera)
    camera.rotation_euler = (math.pi / 2.0, 0.0, 0.0)
    scene.camera = camera
    return camera


def create_compositor(scene, stellar_view, galaxy_view):
    tree = bpy.data.node_groups.new("Deep field exposure", "CompositorNodeTree")
    scene.compositing_node_group = tree
    tree.interface.new_socket(name="Image", in_out="OUTPUT", socket_type="NodeSocketColor")
    exposure = add_node(tree, "CompositorNodeRLayers", "Distant starlight", 0, 0)
    exposure.scene = scene
    exposure.layer = stellar_view.name
    galaxies = add_node(tree, "CompositorNodeRLayers", "Galaxy and lens light", 500, -320)
    galaxies.scene = scene
    galaxies.layer = galaxy_view.name
    streaks = add_node(tree, "CompositorNodeGlare", "Four-point optical spikes", 250, 0)
    streaks.inputs["Type"].default_value = "Streaks"
    streaks.inputs["Quality"].default_value = "High"
    streaks.inputs["Threshold"].default_value = 0.58
    streaks.inputs["Streaks"].default_value = 4
    streaks.inputs["Streaks Angle"].default_value = 0.0
    streaks.inputs["Strength"].default_value = 0.43
    streaks.inputs["Fade"].default_value = 0.82
    composite = add_node(tree, "ShaderNodeMix", "Add star and galaxy exposure", 750, 0)
    composite.data_type = "RGBA"
    composite.blend_type = "ADD"
    composite.inputs["Factor"].default_value = 1.0
    rgba_inputs = {socket.name: socket for socket in composite.inputs if socket.enabled}
    final_light = next(socket for socket in composite.outputs if socket.enabled)
    output = add_node(tree, "NodeGroupOutput", "Final exposure", 1000, 0)
    tree.links.new(exposure.outputs["Image"], streaks.inputs["Image"])
    tree.links.new(galaxies.outputs["Image"], rgba_inputs["A"])
    tree.links.new(streaks.outputs["Image"], rgba_inputs["B"])
    tree.links.new(final_light, output.inputs["Image"])


def build_scene(layers):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.name = "PixShell deep field"
    scene["Coordinates"] = "Angular positions from PixShell with logarithmic radial compression"
    scene["Geometry"] = "Regenerate from a PixShell build with Blender/Build deep field.py"
    scene["Layout"] = "Snapshot of one generated universe. Rebuilding generates a different layout."
    scene["Lensing"] = "Apparent background positions at the starting camera. PixShell recalculates lensing in flight."
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = 64
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.use_denoising = False
    scene.cycles.transparent_max_bounces = 64
    # Sample the pixel footprint without spreading it into adjacent pixels.
    scene.cycles.pixel_filter_type = "BOX"
    scene.cycles.filter_width = 1.0
    scene.render.resolution_x, scene.render.resolution_y = RESOLUTION
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_depth = "16"
    scene.view_settings.view_transform = "Standard"

    world = bpy.data.worlds.new("Deep space")
    world.node_tree.nodes.get("Background").inputs["Strength"].default_value = 0.0
    scene.world = world

    camera = create_camera(scene)
    collection = bpy.data.collections.new("Procedural emitters")
    scene.collection.children.link(collection)
    emitter_collections = {}
    for layer, name in LAYER_NAMES.items():
        material = create_emission_material(f"{name} emission", textured=layer == "Galaxy")
        geometry = create_emitter_geometry(material, camera)
        emitter_collection = bpy.data.collections.new(name)
        collection.children.link(emitter_collection)
        create_layer(emitter_collection, name, layers[layer], geometry)
        emitter_collections[layer] = emitter_collection
    for morphology, name in SURFACE_NAMES.items():
        family = bpy.data.collections.new(name)
        emitter_collections["Galaxy"].children.link(family)
        for subtype, name in enumerate(SUBTYPE_NAMES[morphology]):
            surface_type = morphology, subtype
            if layers[surface_type].positions:
                material = create_emission_material(name, surface_type=surface_type)
                geometry = create_emitter_geometry(material, camera, oriented=True)
                create_layer(family, name, layers[surface_type], geometry)

    overview = scene.view_layers[0]
    overview.name = "Overview"
    overview.use = False
    stellar_view = scene.view_layers.new("Stellar exposure")
    galaxy_view = scene.view_layers.new("Galaxy exposure")
    stellar_view.layer_collection.children[collection.name].children[emitter_collections["Galaxy"].name].exclude = True
    galaxy_view.layer_collection.children[collection.name].children[emitter_collections["Star"].name].exclude = True
    create_compositor(scene, stellar_view, galaxy_view)

    for screen in bpy.data.screens:
        for area in screen.areas:
            if area.type == "VIEW_3D":
                area.spaces.active.region_3d.view_perspective = "CAMERA"
                area.spaces.active.clip_end = camera.data.clip_end


def main():
    blender_directory = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pixshell", type=Path, default=blender_directory.parent / "target" / "release" / "pixshell.exe")
    parser.add_argument("--output", type=Path, default=blender_directory / "PixShell deep field.blend")
    arguments = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])

    layers = read_catalog(arguments.pixshell.resolve())
    build_scene(layers)
    bpy.context.preferences.filepaths.save_version = 0
    result = bpy.ops.wm.save_as_mainfile(filepath=str(arguments.output.resolve()), compress=True)
    if "FINISHED" not in result:
        raise RuntimeError(f"Could not save {arguments.output}")
    counts = ", ".join(f"{name} {len(layers[layer].positions):,}" for layer, name in LAYER_NAMES.items())
    surfaces = sum(len(layers[surface_type].positions) for surface_type in SURFACE_TYPES)
    print(f"Saved {arguments.output} ({counts}, galaxy surfaces {surfaces:,})")


if __name__ == "__main__":
    main()

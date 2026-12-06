cbuffer Projection : register(b0)
{
    float2 pixelToClip;
    float support;
    float padding;
};

struct Particle
{
    float2 center : CENTER;
    float2 radii : RADII;
    float3 color : COLOR0;
    float3 axis : AXIS;
    uint surface : SURFACE;
    float3 volume : VOLUME;
    uint4 compactPalette : COMPACT_PALETTE;
};

struct Fragment
{
    float4 position : SV_Position;
    nointerpolation float2 center : CENTER;
    nointerpolation float4 profile : PROFILE;
    nointerpolation float3 color : COLOR0;
    nointerpolation float3 axis : AXIS;
    nointerpolation uint surface : SURFACE;
    nointerpolation float3 volume : VOLUME;
    nointerpolation uint4 compactPalette : COMPACT_PALETTE;
};

Fragment StellarVertex(Particle particle, uint vertex : SV_VertexID)
{
    static const float2 corners[6] = {
        float2(-1, -1), float2(1, -1), float2(-1, 1),
        float2(-1, 1), float2(1, -1), float2(1, 1)
    };

    // Let the fragment cutoff own edge inclusion, independently of raster rounding.
    precise float2 localExtent = support * particle.radii;
    if (particle.surface == 0u)
        localExtent += particle.axis.z * (0.5 + particle.radii);
    float2 direction = abs(particle.axis.xy);
    precise float2 extent = float2(
        direction.x * localExtent.x + direction.y * localExtent.y,
        direction.y * localExtent.x + direction.x * localExtent.y
    );
    float2 pixel = particle.center + (extent + 1.0 / 64.0) * corners[vertex];

    Fragment fragment;
    fragment.position = float4(pixel * pixelToClip + float2(-1, 1), 0, 1);
    fragment.center = particle.center;
    fragment.profile = float4(rcp(particle.radii), localExtent);
    fragment.color = particle.color;
    fragment.axis = particle.axis;
    fragment.surface = particle.surface;
    fragment.volume = particle.volume;
    fragment.compactPalette = particle.compactPalette;
    return fragment;
}

float CubicWeight(float value)
{
    float t = saturate(value);
    return t * t * (3.0 - 2.0 * t);
}

float TextureHash(int2 cell, uint salt)
{
    uint bits = asuint(cell.x) * 0x9e3779b9u ^ asuint(cell.y) * 0x85ebca6bu ^ salt;
    bits = (bits ^ (bits >> 16)) * 0x7feb352du;
    bits = (bits ^ (bits >> 15)) * 0x846ca68bu;
    bits ^= bits >> 16;
    return (bits >> 8) * (1.0 / 16777216.0);
}

float TextureNoise(float2 p, uint salt)
{
    float2 corner = floor(p);
    float2 delta = p - corner;
    int2 cell = int2(corner);
    float u = CubicWeight(delta.x);
    float v = CubicWeight(delta.y);
    float top = lerp(TextureHash(cell, salt), TextureHash(cell + int2(1, 0), salt), u);
    float bottom = lerp(TextureHash(cell + int2(0, 1), salt), TextureHash(cell + int2(1, 1), salt), u);
    return lerp(top, bottom, v);
}

uint ArmCount(uint subtype, uint variant)
{
    if (subtype == 1u)
        return 2u;
    if (subtype == 3u && variant == 0u)
        return 1u;
    if (variant == 1u)
        return 3u;
    if ((subtype == 0u || subtype == 2u) && variant == 2u)
        return 4u;
    return 2u;
}

float2 SpiralHarmonic(float2 p, float r2, uint count)
{
    float denominator = max(r2, 0.06);
    float2 squared = float2(p.x * p.x - p.y * p.y, 2.0 * p.x * p.y) / denominator;
    if (count == 1u)
        return p / sqrt(denominator);
    if (count == 3u)
    {
        return float2(squared.x * p.x - squared.y * p.y,
            squared.y * p.x + squared.x * p.y) / sqrt(denominator);
    }
    if (count == 4u)
        return float2(squared.x * squared.x - squared.y * squared.y, 2.0 * squared.x * squared.y);
    if (count > 4u)
    {
        float2 radial = p / sqrt(denominator);
        float2 harmonic = squared;
        [loop]
        for (uint exponent = 3u; exponent <= count; ++exponent)
        {
            harmonic = float2(harmonic.x * radial.x - harmonic.y * radial.y,
                harmonic.y * radial.x + harmonic.x * radial.y);
        }
        return harmonic;
    }
    return squared;
}

float3 DecodeCompactColor(uint packed)
{
    return float3(packed & 1023u, (packed >> 10) & 1023u, (packed >> 20) & 1023u)
        * (1.0 / 1023.0);
}

float CloudFill(float2 p, float radius)
{
    float ratio = dot(p, p) / (radius * radius);
    return sqrt(max(1.0 - ratio, 0.0)) * (1.0 - CubicWeight((ratio - 0.49) / 0.51));
}

float CloudShell(float offset, float radius, float width)
{
    float outer = radius + width * 0.83;
    float inner = max(radius - width * 0.79, 0.0);
    float distance = offset * offset;
    float thickness = outer * outer - inner * inner;
    float column = sqrt(max(outer * outer - distance, 0.0))
        - sqrt(max(inner * inner - distance, 0.0));
    float taper = 1.0 - CubicWeight((offset - radius + 0.20 * width) / width);
    return column * taper / sqrt(thickness);
}

float CloudArcWeight(float sector)
{
    return 0.055 + 0.945 * CubicWeight((sector + 0.16) / 0.50);
}

float3 CloudArc(float offset, float radius, float width, float sector)
{
    float warpedRadius = max(radius + 0.17 * sector, 0.08);
    width *= 0.88 + 0.33 * sector;
    float impact = CloudArcWeight(sector);
    float edge = CloudShell(offset, warpedRadius + 0.25 * width, width * 0.64);
    float cool = CloudShell(offset, max(warpedRadius - 0.65 * width, 0.07), width * 1.49);
    return float3((0.92 * edge + 0.13 * cool) * impact, 0.84 * cool * impact, 0.63 * cool);
}

float3 CloudShock(float normal, float width, float fade)
{
    float heated = CloudFill(float2(normal, 0.0), width * 0.61);
    float cooling = CloudFill(float2(normal + width * 0.88, 0.0), width * 1.04);
    return float3(0.92 * heated + 0.12 * cooling, 0.89 * cooling, 0.19 * cooling) * fade;
}

float3 CloudLobes(float x, float y, float cavity, float width)
{
    float axial = abs(y);
    float span = 0.105 + axial * (0.71 - 0.28 * cavity) - 0.15 * axial * axial;
    float crosswind = x - y * (0.08 + 0.19 * axial);
    float wall = (abs(crosswind) - span) / (1.0 + axial * 0.43);
    float interior = CloudFill(float2(crosswind, 0.0), span * 1.04);
    float envelope = CubicWeight((axial - 0.028) / 0.18)
        * (1.0 - CubicWeight((axial - 0.62) / 0.30));
    float shell = CloudFill(float2(wall, 0.0), 0.054 + 0.56 * width);
    float offAxis = CloudFill(float2(crosswind - y * (0.54 - 0.30 * axial), 0.0), 0.031 + 0.50 * width);
    float waist = CloudFill(float2(x, 2.9 * y), 0.29 + 0.50 * width);
    float opening = CubicWeight((0.42 - crosswind * y) / 0.42);
    return float3(
        envelope * (0.51 * shell * opening + 0.25 * interior),
        envelope * (0.70 * offAxis + 0.19 * shell + 0.12 * interior),
        2.30 * waist + 0.36 * interior * envelope);
}

float3 CloudPillar(float x, float y, float center, float tip, float thickness)
{
    float progress = saturate((y + 0.72) / (tip + 0.72));
    float width = (0.127 + thickness * 0.45) * (1.0 - 0.51 * progress);
    x -= center + (0.12 + 0.27 * center) * progress * progress;
    float top = tip - 0.51 * x * x / width;
    float head = y - top;
    float cap = CloudFill(float2(x, 0.0), width * 1.24)
        * CloudFill(float2(head, 0.0), 0.032 + 0.32 * thickness);
    float limb = CloudFill(float2(x - 0.78 * width, 0.0), width * 0.48);
    float core = CloudFill(float2(x, 0.0), width) * (1.0 - CubicWeight((head + 0.10) / 0.120));
    float litSide = limb * (0.25 + 0.75 * progress) * (1.0 - CubicWeight((head + 0.07) / 0.126));
    float evaporating = CloudFill(float2(x - 0.22 * width, 0.0), width * 1.42)
        * CloudFill(float2(head - 0.05, 0.0), 0.066 + 0.33 * thickness);
    return float3(0.59 * cap + 0.50 * litSide + 0.09 * core, 0.73 * evaporating + 0.23 * litSide, 2.6 * core);
}

float3 CloudReflection(float2 p, float width)
{
    float along = -0.75 * p.x + 0.66 * p.y;
    float across = 0.66 * p.x + 0.75 * p.y;
    float fold = across - 0.12 * along * along + 0.095 * along;
    float sheet = CloudFill(float2(fold + 0.07, 0.59 * (along + 0.08)), 0.50 + width * 0.32);
    float shoulder = CloudFill(float2(fold - 0.19, 0.51 * (along - 0.15)), 0.32 + width * 0.43);
    float ridge = CloudFill(float2(fold + 0.16 - 0.085 * along, 0.0), 0.045 + 0.74 * width);
    float column = 0.71 * sheet + 0.43 * shoulder;
    float2 distance = p + float2(0.69, -0.58);
    float light = 1.0 / (0.70 + 1.27 * dot(distance, distance));
    return float3(
        light * column * (0.68 + 0.23 * ridge),
        light * (0.63 * shoulder + 0.38 * ridge * sheet),
        0.82 * column + 0.25 * ridge * sheet);
}

float3 CloudDiffuse(float density)
{
    float luminous = min(density, 1.0);
    return density * float3(0.27 + 0.73 * luminous, 0.91 - 0.53 * luminous, 1.0);
}

float3 CloudKeyhole(float2 p, float cavity, float width)
{
    float z = (0.07 - 0.3883228 * p.x - 0.43597 * p.y) / 0.8335616;
    float u = 0.8192 * p.x - 0.5736 * z;
    float v = 0.9397 * p.y - 0.3420 * (0.5736 * p.x + 0.8192 * z);
    float radius = 0.15 + 0.36 * (cavity - 0.66);
    float2 upper = float2((u - 0.13 + 0.22 * (v - 0.09)) / radius, (v - 0.09) / (radius * 1.06));
    float2 lower = float2((u - 0.26 - 0.30 * (v + 0.12)) / (radius * 0.73), (v + 0.12) / (radius * 0.84));
    float upper2 = dot(upper, upper);
    float lower2 = dot(lower, lower);
    float overlap = max(0.40 - abs(upper2 - lower2), 0.0);
    float distance = min(upper2, lower2) - 0.625 * overlap * overlap;
    float material = CubicWeight((distance - 0.6084) / 0.646);
    float veil = CloudFill(float2(u + 0.07 - 0.15 * v, v * 0.79), 0.86 + 0.11 * width);
    float fold = CloudFill(float2(u + 0.34 + 0.25 * v, v - 0.17), 0.47 + 0.33 * width);
    float column = material * (0.77 * veil + 0.31 * fold);
    float2 source = float2(u + 0.27, v - 0.12);
    float light = 1.0 / (0.64 + 2.15 * dot(source, source));
    return float3(0.79 * column * light, material * light * (0.41 * fold + 0.21 * veil), 0.81 * column);
}

float3 CloudColumns(float2 p, uint mode, float cavity, float width, float3 sectors, float reflection)
{
    float x = p.x;
    float y = p.y;
    float radius = length(p);
    float axial = abs(y);
    float density;
    switch (mode)
    {
        case 0u:
        {
            float keyhole = CubicWeight((cavity - 0.66) / 0.17);
            if (keyhole == 1.0)
                return CloudKeyhole(p, cavity, width);
            float core = 1.0 - CubicWeight(radius / (0.36 + 0.44 * cavity));
            density = 0.54 * CloudFill(p, 0.82 + width * 0.36) * (0.78 + 0.22 * core)
                + 0.31 * CloudFill(p + float2(0.33, -0.15), 0.43 + width)
                + 0.21 * CloudFill(p + float2(-0.28, 0.24), 0.36 + width);
            if (keyhole == 0.0)
                return CloudDiffuse(density);
            return lerp(CloudDiffuse(density), CloudKeyhole(p, cavity, width), keyhole);
        }
        case 1u:
            return CloudArc(radius, 0.44 + 0.40 * cavity, width, sectors.x);
        case 2u:
        {
            float outer = 0.49 + 0.40 * cavity;
            float band = min(0.61 * width, 0.083);
            return 0.74 * CloudArc(radius, outer, band, sectors.x)
                + 0.66 * CloudArc(length(p + float2(0.091, -0.060)), outer * 0.67, band * 0.89, sectors.y)
                + 0.51 * CloudArc(length(p + float2(-0.045, 0.108)), outer * 0.39, band * 0.81, sectors.z);
        }
        case 3u:
            return CloudLobes(x, y, cavity, width);
        case 4u:
            return 0.83 * CloudLobes(x, y, cavity, width)
                + 0.49 * CloudLobes(0.50 * x - 0.866 * y, 0.866 * x + 0.50 * y, cavity, width);
        case 5u:
        {
            float majorRadius = 0.22 + 0.48 * cavity + 0.14 * sectors.x;
            density = CloudFill(float2(radius - majorRadius, 0.0), width * 1.25) * CloudArcWeight(sectors.x);
            break;
        }
        case 6u:
        {
            float wall = CloudShell(abs(x), 0.23 + cavity * 0.24 + 0.15 * y * y, width);
            density = wall * (1.0 - CubicWeight((axial - 0.58) / 0.30))
                * (0.68 + 0.32 * CloudFill(float2(axial - 0.57, 0.0), 0.21));
            break;
        }
        case 7u:
        {
            float curvature = 1.06 + 0.95 * cavity;
            float front = 0.28 + 0.28 * cavity - curvature * x * x;
            float normal = sqrt(1.0 + 4.0 * curvature * curvature * x * x);
            float fade = CubicWeight((y + 0.88) / 0.58) * (1.0 - CubicWeight((x * x - 0.24) / 0.51));
            return CloudShock((y - front) / normal, width, fade);
        }
        case 8u:
        {
            if (reflection == 1.0)
                return CloudReflection(p, width);
            float filamentWidth = 0.023 + width * 0.40;
            float spread = 0.12 + 0.28 * cavity;
            float fade = 1.0 - CubicWeight((axial - 0.53) / 0.37);
            float track = x - 0.34 * y;
            float curvature = y * y;
            float3 shock = CloudShock(track + spread - 0.38 * curvature, filamentWidth, fade * 0.74)
                + CloudShock(track + 0.32 * curvature, filamentWidth, fade * 0.92)
                + CloudShock(track - spread + 0.41 * curvature, filamentWidth, fade * 0.69);
            if (reflection == 0.0)
                return shock;
            return lerp(shock, CloudReflection(p, width), reflection);
        }
        case 9u:
        {
            float separation = 0.21 + cavity * 0.17;
            float3 towers = CloudPillar(x, y, -separation, 0.61, width)
                + 0.84 * CloudPillar(x, y, 0.0, 0.39, width)
                + 0.70 * CloudPillar(x, y, separation, 0.22, width);
            float roots = CloudFill(float2(x, 2.1 * (y + 0.71)), 0.72);
            return towers * CubicWeight((y + 0.84) / 0.24) + float3(0.14, 0.16, 1.14) * roots;
        }
        case 10u:
        {
            float shift = x - (0.08 + 0.17 * cavity) * y * axial;
            float jetWidth = 0.036 + width * 0.36 + axial * 0.052;
            float terminal = CloudFill(float2(axial - 0.71, 0.0), 0.071);
            float beam = (0.46 + 0.54 * CloudFill(float2(axial - 0.68, 0.0), 0.13))
                * (1.0 - CubicWeight((axial - 0.77) / 0.18));
            density = beam * CloudFill(float2(shift, 0.0), jetWidth)
                + 0.42 * terminal * CloudFill(float2(abs(shift) - jetWidth * 0.74, 0.0), jetWidth);
            break;
        }
        default:
            density = 0.77 * CloudFill(p, 0.38 + width * 0.6)
                + 0.27 * CloudFill(float2(x * 0.92, y), 0.62 + 0.31 * cavity);
            break;
    }
    return CloudDiffuse(density);
}

// Match the CPU's compact projected gas and dust field.
float3 CloudTexture(float2 p, uint surface, float detail, float minor, uint4 palette)
{
    float3 gas = DecodeCompactColor(palette.x);
    float3 filaments = DecodeCompactColor(palette.y);
    float dust = DecodeCompactColor(palette.z).x;
    uint mode = (surface >> 3) & 15u;
    float cavity = 0.08 + ((surface >> 7) & 31u) * (0.82 / 31.0);
    float width = 0.02 + ((surface >> 12) & 31u) * (0.33 / 31.0);
    float detailStrength = ((surface >> 17) & 31u) * (1.0 / 31.0);
    float reflection = mode == 8u ? 1.0 - CubicWeight((cavity - 0.24) / 0.19) : 0.0;
    bool thin = (mode >= 1u && mode <= 8u) || mode == 10u;
    float transition = thin ? lerp(7.1 - 8.0 * width, 3.8, reflection) : 3.8;
    detail *= CubicWeight((minor - 1.0) / transition);
    float integrated = 0.31 * exp(-0.91 * dot(p, p)) * (1.0 - detail);
    p *= 0.49;
    float r2 = dot(p, p);
    float rim = 1.0 - CubicWeight((r2 - 0.61) / 0.39);
    float body = 0.0;
    float excited = 0.0;
    [branch]
    if (detail > 0.0 && rim > 0.0)
    {
        float footprint = CubicWeight((minor - 2.0) / 6.0);
        float textureStrength = (0.46 + 0.54 * detailStrength) * footprint;
        float coarse = TextureNoise(float2(3.8 * p.x + 1.6 * p.y, 4.5 * p.y - 0.9 * p.x), surface);
        float drift = TextureNoise(float2(2.9 * p.x - 1.1 * p.y, 3.6 * p.y + p.x), surface ^ 0x958a54e1u);
        float filamentNoise = TextureNoise(float2(10.8 * p.x - 4.1 * p.y, 16.9 * p.y + 3.3 * p.x),
            surface ^ 0x6cb38479u);
        float fine = filamentNoise;
        if (minor > 8.0)
        {
            float grain = TextureNoise(float2(25.7 * p.x + 17.3 * p.y, 24.9 * p.y - 18.1 * p.x),
                surface ^ 0xdb256e43u);
            fine = lerp(filamentNoise, grain, 0.39 * CubicWeight((minor - 8.0) / 8.0));
        }
        float displacement = (0.23 + 0.36 * width) * textureStrength;
        float2 warped = p + displacement * (float2(coarse, drift) - 0.5);
        float3 sectors = 0.0;
        [branch]
        if (mode == 1u || mode == 2u || mode == 5u)
        {
            float2 bearing = p / sqrt(max(r2, 0.035));
            [unroll]
            for (uint index = 0u; index < 3u; ++index)
            {
                float frequency = 2.15 + 0.61 * index;
                float offset = index * 2.21;
                sectors[index] = (2.0 * TextureNoise(bearing * frequency + float2(offset, -offset), surface) - 1.0)
                    * (0.58 + 0.42 * textureStrength);
            }
        }
        float3 columns = CloudColumns(warped, mode, cavity, width, sectors, reflection);
        float comb = 0.54 * coarse + 0.46 * fine;
        float strands = CubicWeight((comb - 0.36) / 0.34);
        float knots = CubicWeight((0.63 * fine + 0.37 * drift - 0.41) / 0.35);
        float fragmented = mode == 7u || mode == 8u || mode == 10u
            ? lerp(strands * strands, 0.41 + 0.59 * strands, reflection) : strands;
        float emission = lerp(1.0, 0.07 + fragmented, textureStrength);
        float opticalDepth = dust * columns.z;
        body = 0.62 * rim * columns.x * emission / (1.0 + 1.8 * opticalDepth);
        excited = 0.59 * rim * columns.y * emission
            * lerp(1.0, 0.54 + 1.18 * knots, textureStrength) / (1.0 + 0.63 * opticalDepth);
    }
    return (0.76 * gas + 0.24 * filaments) * integrated + detail * (gas * body + filaments * excited);
}

float SmoothStellarSystem(float r2, uint surface, float detail, float minor)
{
    float unresolved = exp(-0.58 * r2);
    if (detail == 0.0)
        return unresolved;
    uint morphology = surface & 7u;
    float profile = ((surface >> 17) & 31u) * (1.0 / 31.0);
    float extent = ((surface >> 22) & 63u) * (1.0 / 63.0);
    float resolved;
    if (morphology == 7u)
    {
        float sersic = 0.75 + 7.25 * profile;
        float effectiveRadius = 0.07 + 0.58 * extent;
        float units = 0.49 * clamp(1.6 * effectiveRadius + 0.38, 0.56, 1.20) / effectiveRadius;
        float seeing = max(0.32 / max(minor, 0.34), 0.10) * units;
        float seeing2 = seeing * seeing;
        float index = 0.5 / sersic;
        float exponent = 2.0 * sersic - 0.327;
        float radialProfile = pow(r2 * units * units + seeing2, index) - pow(seeing2, index);
        resolved = 0.96 * exp(-exponent * max(radialProfile, 0.0))
            * (1.0 - CubicWeight((r2 - 4.0) / 5.0));
    }
    else
    {
        float outerRadius = 0.48 + 0.46 * profile;
        float coreRadius = 0.075 + 0.345 * extent;
        float ratio = outerRadius / coreRadius;
        float edge = rsqrt(1.0 + ratio * ratio);
        float size = 0.49 * ratio;
        float radius2 = r2 * size * size;
        float enclosed = max((rsqrt(1.0 + radius2) - edge) / (1.0 - edge), 0.0);
        resolved = 0.94 * enclosed * enclosed;
    }
    return lerp(unresolved, resolved, detail);
}

// Keep this material in step with the software implementation in galaxy_texture.rs.
float3 GalaxyTexture(float2 p, uint surface, float detail, float minor, uint4 compactPalette)
{
    float x = p.x;
    float y = p.y;
    float r2 = x * x + y * y;
    if (r2 >= 9.0 && detail == 1.0)
        return 0.0;
    [branch]
    if ((surface & 0x003fffffu) == 8u)
    {
        if (compactPalette.w == 0u)
            return 0.0;
        // Match the unresolved stellar and gas populations in galaxy_texture.rs.
        // Angular structure is rendered only by the recipe's volume.
        float3 old = DecodeCompactColor(compactPalette.x);
        float3 young = DecodeCompactColor(compactPalette.y);
        float3 gas = DecodeCompactColor(compactPalette.z);
        float radius = sqrt(r2);
        float concentration = 10.0 + ((surface >> 22) & 63u) * (11.0 / 64.0);
        float bulge = 0.88 * exp(-concentration * r2);
        float rim = 1.0 - CubicWeight((radius - 1.65) / 0.65);
        float disk = (0.25 + 0.30 * CubicWeight(radius / 0.82)) * exp(-1.58 * radius) * rim;
        float unresolved = exp(-0.5 * r2) * (1.0 - detail);
        float3 mixColor = 0.72 * old + 0.26 * young + 0.045 * gas;
        float3 envelope = old * (bulge + 0.42 * disk) + young * (0.58 * disk) + gas * (0.10 * disk);
        return mixColor * unresolved + envelope * detail;
    }
    uint morphology = surface & 7u;
    [branch]
    if (morphology == 5u)
        return CloudTexture(p, surface, detail, minor, compactPalette);
    [branch]
    if (morphology >= 6u)
        return SmoothStellarSystem(r2, surface, detail, minor);
    float r = sqrt(r2);
    float base = detail == 1.0 ? 0.0 : exp(-0.5 * r2) * (1.0 - detail);
    uint subtype = (surface >> 28) & 3u;
    bool authored = compactPalette.w != 0u;
    bool authoredBarred = authored && morphology == 2u && subtype == 1u;
    float concentration = 10.0 + ((surface >> 22) & 63u) * (11.0 / 64.0);
    float coreRadius = subtype == 1u && (morphology == 2u || morphology == 4u) && !authoredBarred
        ? 0.39 * x * x + 1.33 * y * y : r2;
    float bulge = exp(-concentration * coreRadius);
    float rim = 1.0 - CubicWeight((r - 1.8) / 1.2);
    float falloff = 1.47 + ((surface >> 3) & 31u) * (0.32 / 32.0);
    float disk = exp(-falloff * r) * rim;
    float hand = (surface & 0x10000u) == 0 ? 1.0 : -1.0;

    float coarseWeight = CubicWeight((minor - 0.75) / 1.9);
    float fineWeight = CubicWeight((minor - 1.9) / 3.3);
    float coarse = 0.5;
    if (coarseWeight > 0.0)
        coarse = lerp(0.5, TextureNoise(p * 3.0, surface), coarseWeight);
    float fine = 0.5;
    if (fineWeight > 0.0)
        fine = TextureNoise(float2(x * 7.0 - y, y * 7.0 + x), surface ^ 0x6cb38479u);
    float mottle = 1.0 + 0.65 * (coarse - 0.5) + fineWeight * 0.55 * (fine - 0.5);
    float skew = 1.0 + 0.36 * clamp(hand * x, -1.0, 1.0);

    float stellarBar = 0.0;
    float nucleus, body, knots;
    if (morphology == 1u)
    {
        const float envelope = subtype == 0u ? 0.44 * exp(-0.9 * r2)
            : subtype == 1u ? 0.72 : subtype == 2u ? 0.79 + 0.22 * r
            : 0.66 + 0.28 * min(abs(x), abs(y));
        nucleus = 0.90;
        body = envelope * disk * mottle * skew;
        knots = 0.0;
    }
    else if (morphology == 2u)
    {
        float phase = ((surface >> 3) & 255u) * (6.28318530718 / 256.0);
        float twist = 0.90 + ((surface >> 11) & 31u) * (0.75 / 32.0);
        uint count = authored ? clamp(compactPalette.w & 15u, 1u, 8u)
            : ArmCount(subtype, surface >> 30);
        float winding = count * (1.0 - 0.13 * max(float(count) - 2.0, 0.0));
        float windingRadius = authoredBarred ? max(r - 0.51, 0.0) : r;
        float bend = windingRadius / (1.0 + 0.32 * windingRadius) * twist * winding;
        float windingRadius2 = windingRadius * windingRadius;
        if (authored && (compactPalette.w & (1u << 20)) != 0u)
            bend += (0.36 * twist * winding) * (windingRadius2 / (1.0 + windingRadius2));
        float angle = phase + hand * bend;
        float asymmetry = 0.0;
        if (authored)
        {
            asymmetry = ((compactPalette.w >> 12) & 255u) * (1.0 / 255.0);
            float directionalShift = asymmetry * 0.52 * (x - 0.47 * y) / (r + 0.32);
            if (authoredBarred)
            {
                directionalShift *= CubicWeight((r - 0.52) / 0.55);
                float barSine, barCosine;
                sincos(phase / count, barSine, barCosine);
                float along = x * barCosine + y * barSine;
                float across = y * barCosine - x * barSine;
                float reach = abs(along);
                float waist = 0.16 - 0.047 * CubicWeight(reach / 0.63);
                float offset = hand * clamp(along * 5.0, -1.0, 1.0)
                    * (0.075 - 0.049 * CubicWeight(reach / 0.64));
                float laneOffset = (across - offset) / 0.045;
                float lane = exp(-laneOffset * laneOffset);
                float obscured = 1.0 - 0.25 * lane * CubicWeight((reach - 0.13) / 0.26);
                float crossBar = across / waist;
                stellarBar = 0.96 * CubicWeight((minor - 0.48) / 1.8) * (1.0 - CubicWeight((reach - 0.31) / 0.42))
                    * exp(-0.9 * reach - 0.5 * crossBar * crossBar) * obscured;
            }
            angle += directionalShift;
        }
        float sine, cosine;
        sincos(angle, sine, cosine);
        float2 harmonic = SpiralHarmonic(p, r2, count);
        float resolution = count > 2u
            ? 0.55 + 0.45 * CubicWeight((minor - count * 0.36) / 1.20) : 1.0;
        float angular = dot(harmonic, float2(cosine, sine)) * resolution;
        float acrossArm = dot(harmonic, float2(-sine, cosine)) * resolution;
        if (authoredBarred && count != 2u)
        {
            float outer = CubicWeight((r - 0.71) / 0.56);
            sincos(angle * (2.0 / count), sine, cosine);
            float2 roots = SpiralHarmonic(p, r2, 2u);
            angular = lerp(dot(roots, float2(cosine, sine)), angular, outer);
            acrossArm = lerp(dot(roots, float2(-sine, cosine)), acrossArm, outer);
        }
        float ridgeBase = max(0.50 + 0.50 * angular, 0.0);
        float ridge;
        if (authored)
        {
            float ridgeSquared = ridgeBase * ridgeBase;
            float widthScale = ((compactPalette.w >> 4) & 255u) * (1.0 / 255.0);
            ridge = lerp(ridgeSquared * ridgeSquared * ridgeSquared, ridgeSquared, widthScale);
        }
        else
            ridge = ridgeBase * ridgeBase * ridgeBase;
        float pattern = subtype < 2u ? 1.0
            : subtype == 2u ? 0.33 + 1.54 * coarse * coarse + fineWeight * (fine - 0.5)
            : 0.43 + 0.78 * CubicWeight(0.52 + x * 0.74 * hand);
        float start = authoredBarred ? CubicWeight((r - 0.38) / 0.28) : CubicWeight(r * 1.8);
        if (authored)
        {
            float fragmentation = CubicWeight((asymmetry - 0.24) / 0.72) * coarseWeight;
            float manyArms = 0.50 + 0.50 * CubicWeight((float(count) - 2.0) / 4.0);
            float sector = CubicWeight(0.52 + hand * (x + 0.64 * y) / (r + 0.38) * 0.48);
            float structure = CubicWeight((0.66 * coarse + 0.34 * fine - 0.29) / 0.51);
            float litSegment = 0.16 + 1.20 * (0.77 * structure + 0.23 * sector);
            pattern *= lerp(1.0, litSegment, manyArms * fragmentation * CubicWeight((r - 0.4) / 0.95));
        }
        float arms = start * ridge * skew * pattern;
        float lane = max(0.43 - abs(acrossArm + 0.34 * hand), 0.0);
        float opacity = 0.62 + ((surface >> 17) & 31u) * (0.35 / 32.0);
        float diskLight = 1.0 - opacity * lane * CubicWeight(angular * 1.45) * CubicWeight(r);
        nucleus = 0.88;
        body = disk * mottle * diskLight * (0.19 + 1.02 * arms);
        knots = 1.6 * arms * disk * (0.30 + 0.70 * coarseWeight);
    }
    else if (morphology == 4u)
    {
        float warp = subtype == 2u ? 0.22 * x * abs(x) * hand
            : subtype == 3u ? 0.28 * (coarse - 0.5) * hand : 0.0;
        float lane = y - 0.14 * hand - 0.26 * (coarse - 0.5) - warp;
        float density = max(1.0 - abs(lane * 3.5), 0.0);
        float opacity = 0.34 + ((surface >> 17) & 31u) * (0.33 / 32.0);
        float dust = 1.0 - opacity * density * density * CubicWeight(r);
        nucleus = 0.96;
        body = 0.70 * disk * mottle * dust * skew;
        knots = subtype == 3u ? coarse * disk * 0.68 : 0.0;
    }
    else
    {
        float patches = coarse * coarse * (1.0 + 0.38 * fineWeight * fine);
        float2 companionOffset = p - float2(0.82 * hand, -0.31 * hand);
        float companion = subtype == 1u ? 0.43 * exp(-7.4 * dot(companionOffset, companionOffset)) : 0.0;
        float outline = subtype < 2u ? 1.0
            : subtype == 2u ? 0.51 + 0.84 * CubicWeight(0.5 + hand * x)
            : 0.49 + 0.72 * CubicWeight(0.52 + hand * (x + 0.44 * y));
        nucleus = subtype == 1u ? 0.82 : 0.62;
        body = disk * skew * outline * (0.29 + 0.72 * patches) + companion;
        knots = 1.35 * disk * patches * coarseWeight + 1.5 * companion;
    }
    [branch]
    if (authored)
    {
        float3 old = DecodeCompactColor(compactPalette.x);
        float3 young = DecodeCompactColor(compactPalette.y);
        float3 gas = DecodeCompactColor(compactPalette.z);
        float3 unresolved = old * 0.72 + young * 0.26 + gas * 0.045;
        float3 resolved = old * (nucleus * bulge + body * 0.30 + stellarBar)
            + young * (body * 0.70) + gas * (knots * 0.28);
        return base * unresolved + detail * resolved;
    }
    float3 galaxy = nucleus * bulge * float3(1.08, 1.0, 0.86)
        + body * float3(0.90, 0.97, 1.11) + knots * float3(0.16, 0.09, 0.24);
    return base + galaxy * detail;
}

float VolumeNoise(float3 position, uint salt)
{
    float plane = floor(position.z);
    uint lower = asuint(int(plane)) * 0xc2b2ae35u ^ salt;
    uint upper = asuint(int(plane) + 1) * 0xc2b2ae35u ^ salt;
    return lerp(TextureNoise(position.xy, lower), TextureNoise(position.xy, upper),
        CubicWeight(position.z - plane));
}

float VolumeThickness(uint morphology, uint variant)
{
    float variation = (float(variant) + 0.5) * 0.25;
    if (morphology == 1u)
        return 0.60 + 0.22 * variation;
    if (morphology == 2u)
        return 0.18 + 0.09 * variation;
    if (morphology == 3u)
        return 0.29 + 0.14 * variation;
    return 0.14 + 0.07 * variation;
}

// Match the finite, inclined emissive and absorbing medium in galaxy_volume.rs.
float4 GalaxyVolume(float2 p, uint surface, float inclination, float minorPixels)
{
    const uint raySteps = 14u;
    float remaining = 9.0 - p.x * p.x - p.y * p.y;
    if (remaining <= 0.0)
        return 0.0;

    uint morphology = surface & 7u;
    uint subtype = (surface >> 28) & 3u;
    float vertical = VolumeThickness(morphology, surface >> 30);
    float sine = saturate(inclination);
    float cosine = sqrt(1.0 - sine * sine);
    float screenY = p.y * sqrt(1.0 - sine * sine * (1.0 - vertical * vertical));
    float inverseVertical = rcp(vertical);
    float inverseSquare = inverseVertical * inverseVertical;
    float quadratic = sine * sine + cosine * cosine * inverseSquare;
    float linearTerm = screenY * sine * cosine * (1.0 - inverseSquare);
    float center = -linearTerm / quadratic;
    float halfRay = sqrt(remaining / quadratic);
    float step = (2.0 / raySteps) * halfRay;
    float first = center - halfRay + 0.5 * step;
    float phase = ((surface >> 3) & 255u) * (6.28318530718 / 256.0);
    float pitch = 0.80 + ((surface >> 11) & 31u) * (0.90 / 32.0);
    float hand = (surface & 0x10000u) == 0 ? 1.0 : -1.0;
    float count = float(ArmCount(subtype, surface >> 30));
    float concentration = 5.2 + ((surface >> 22) & 63u) * (4.0 / 64.0);
    float dustAmount = 3.8 + ((surface >> 17) & 31u) * (2.1 / 32.0);
    float luminosityStep = step * (0.67 * inverseVertical);
    float fineWeight = CubicWeight((minorPixels - 7.0) / 17.0);
    float2 spiralAxis = float2(1.0, 0.0);
    if (morphology == 2u)
    {
        float orientation = float((surface * 0x9e3779b9u) >> 24) * (6.28318530718 / 256.0);
        spiralAxis = float2(cos(orientation), sin(orientation));
    }
    float3 transmission = 1.0;
    float3 light = 0.0;

    [loop]
    for (uint index = 0u; index < raySteps; index++)
    {
        float t = first + index * step;
        float x = p.x;
        float diskY = screenY * cosine + t * sine;
        float diskZ = (-screenY * sine + t * cosine) * inverseVertical;
        float r2 = x * x + diskY * diskY;
        float r = sqrt(r2);
        float z2 = diskZ * diskZ;
        float density = VolumeNoise(float3(6.2 * x, 6.2 * diskY, 3.8 * diskZ), surface ^ 0x98b1483du);
        float fine = 0.5;
        [branch]
        if (fineWeight > 0.0 && morphology != 1u)
        {
            fine = VolumeNoise(float3(
                12.8 * x - 7.1 * diskY + 2.8 * diskZ + 1.8 * density,
                7.1 * x + 12.8 * diskY - 3.9 * diskZ + 0.7 * density,
                7.1 * diskZ + 0.99 * diskY),
                surface ^ 0x4bddbf5du);
        }
        float patchCoarse = CubicWeight((density - 0.43) / 0.39);
        float patchFine = CubicWeight((0.42 * density + 0.66 * fine - 0.40) / 0.42);
        float patch = lerp(patchCoarse, patchFine, 0.84 * fineWeight);
        float rim = CubicWeight((3.0 - r) / 0.75);
        float height = 0.60 + 0.18 * r;
        float disk = exp(-1.28 * r - 1.8 * z2 / (height * height)) * rim * (0.76 + 0.48 * density);
        float coreRadius = (morphology == 2u || morphology == 4u) && subtype == 1u
            ? 0.43 * x * x + 1.25 * diskY * diskY : r2;
        float bulge = exp(-concentration * coreRadius - 3.7 * z2);
        float old, young, knots, lanes;
        if (morphology == 1u)
        {
            float spheroid = exp(-1.9 * sqrt(r2 + 0.72 * z2)) * rim;
            old = 0.68 * bulge + 0.58 * spheroid;
            young = 0.14 * disk;
            knots = 0.08 * patch * disk;
            lanes = 0.10;
        }
        else if (morphology == 2u)
        {
            float angle = r2 > 1e-8 ? atan2(diskY, x) : 0.0;
            float2 direction = float2(x, diskY) / max(r, 0.0001);
            float along = dot(direction, spiralAxis);
            float across = direction.y * spiralAxis.x - direction.x * spiralAxis.y;
            float harmonic = 2.0 * along * across;
            float bend = (0.82 * across + 0.37 * harmonic) * r / (1.0 + 0.40 * r);
            float winding = count * pitch * r / (1.0 + 0.32 * r);
            float wave = count * angle - phase - hand * (winding + 0.43 * diskZ)
                + bend + 0.30 * fineWeight * (density - 0.5);
            float ridgeFloor = 0.26 + 0.20 * along - 0.10 * harmonic;
            float ridge = CubicWeight((cos(wave) - ridgeFloor) / (1.0 - ridgeFloor));
            float armBranch = CubicWeight((cos(wave - hand * (0.57 + 0.10 * r)) - 0.76) / 0.24);
            float armEnd = CubicWeight((2.48 + 0.74 * along + 0.30 * harmonic - r) / 0.55);
            float radialArm = CubicWeight(r * 1.7) * armEnd;
            float arms = (ridge * ridge + 0.43 * armBranch * fineWeight * patch) * radialArm
                * (0.76 + 0.24 * hand * clamp(x, -1.0, 1.0))
                * (0.86 + 0.34 * along + 0.13 * harmonic);
            float armGas = CubicWeight(ridge + armBranch * fineWeight) * radialArm;
            float lane = CubicWeight((cos(wave + hand * 0.59) - 0.74) / 0.26);
            old = 0.78 * bulge + disk * (0.12 + 0.51 * arms);
            young = disk * (0.055 * armGas + 1.02 * arms);
            knots = disk * (0.07 * armGas + 1.38 * arms) * patch;
            lanes = 1.34 * lane * CubicWeight(r * 2.1) * armEnd;
        }
        else if (morphology == 3u)
        {
            old = 0.60 * bulge + 0.39 * disk;
            young = disk * (0.20 + 0.24 * patch);
            knots = disk * (0.24 + 1.02 * patch) * patch;
            lanes = 0.34 + 0.43 * density;
        }
        else
        {
            old = 0.74 * bulge + 0.49 * disk;
            young = disk * (0.25 + 0.16 * patch);
            knots = disk * patch * 0.49;
            lanes = 0.74 + 0.51 * density;
        }

        float colorPhase = 7.4 * x + 5.1 * diskY + 3.3 * diskZ + phase;
        float colorWave = sin(colorPhase);
        float warm = CubicWeight((colorWave + 0.25) / 0.85);
        float reddened = 0.65 + 0.35 * density;
        float dustHeight = diskZ + (0.016 + 0.036 * fineWeight) * colorWave;
        float opacity =
            dustAmount * lanes * reddened * exp(-1.47 * r - 35.0 * dustHeight * dustHeight) * step;
        float cool = knots * (1.0 - warm);
        float rose = knots * warm;
        float3 emission =
            float3(1.31, 0.91, 0.56) * old + float3(0.30, 0.70, 1.33) * young
            + float3(0.16, 1.22, 1.73) * cool + float3(1.52, 0.36, 0.85) * rose;
        float3 attenuation = exp(-opacity * float3(0.73, 1.0, 1.29));
        light += transmission * sqrt(attenuation) * emission * luminosityStep;
        transmission *= attenuation;
    }

    float brightness = max(light.r, max(light.g, light.b));
    float opacity = saturate(1.0 - dot(transmission, float3(0.2126, 0.7152, 0.0722)));
    return float4(light / (1.0 + 0.42 * brightness), opacity);
}

// Match the software pixel response for the smallest light sources.
float ErrorFunction(float x)
{
    float t = rcp(1.0 + 0.3275911 * abs(x));
    float p = ((((1.0614054 * t - 1.4531521) * t + 1.4214138) * t - 0.28449672) * t
        + 0.2548296) * t;
    return (x < 0.0 ? -1.0 : 1.0) * (1.0 - p * exp(-x * x));
}

float PointWeight(float delta, float inverseSigma, float extent, float response)
{
    float distance = abs(delta);
    float sigma = rcp(inverseSigma);
    float inverse = 0.70710678118 * inverseSigma;
    float upper = ErrorFunction((distance + 0.5) * inverse);
    float lower = ErrorFunction((distance - 0.5) * inverse);
    float integrated = 1.2533141 * sigma * max(upper - lower, 0.0);
    float normalized = distance * inverseSigma;
    float centered = distance <= extent - response * (0.5 + sigma)
        ? exp(-0.5 * normalized * normalized) * (1.0 - response) : 0.0;
    return centered + integrated * response;
}

float4 StellarPixel(Fragment fragment) : SV_Target
{
    float2 offset = fragment.position.xy - fragment.center;
    if (fragment.surface != 0u)
    {
        float2 local = float2(
            offset.x * fragment.axis.x + offset.y * fragment.axis.y,
            offset.y * fragment.axis.x - offset.x * fragment.axis.y
        );
        clip(fragment.profile.zw - abs(local));
        float2 p = local * fragment.profile.xy;
        float minor = rcp(fragment.profile.y);
        float4 color = 0.0;
        [branch]
        if (fragment.volume.x < 1.0)
            color.rgb = GalaxyTexture(p, fragment.surface, fragment.axis.z, minor,
                fragment.compactPalette);
        [branch]
        if (fragment.volume.x > 0.0)
        {
            float4 volume = GalaxyVolume(p, fragment.surface, fragment.volume.y, minor);
            color.rgb = lerp(color.rgb, volume.rgb, fragment.volume.x);
            color.a = volume.a * fragment.volume.z * fragment.volume.x;
        }
        return float4(fragment.color * color.rgb, color.a);
    }
    clip(fragment.profile.zw - abs(offset));
    if (fragment.axis.z > 0.0)
    {
        float weightX = PointWeight(offset.x, fragment.profile.x, fragment.profile.z, fragment.axis.z);
        float weightY = PointWeight(offset.y, fragment.profile.y, fragment.profile.w, fragment.axis.z);
        return float4(fragment.color * (weightX * weightY), 0);
    }
    float2 distance = offset * fragment.profile.xy;
    float intensity = exp(-0.5 * dot(distance, distance));
    return float4(fragment.color * intensity, 0);
}

Texture2D<float4> accumulatedLight : register(t0);

float4 PresentVertex(uint vertex : SV_VertexID) : SV_Position
{
    return float4(vertex == 1 ? 3 : -1, vertex == 2 ? -3 : 1, 0, 1);
}

float4 PresentPixel(float4 position : SV_Position) : SV_Target
{
    // The sRGB output view encodes the clamped linear color after accumulation.
    return float4(saturate(accumulatedLight.Load(int3(int2(position.xy), 0)).rgb), 1);
}

cbuffer FormationProjection : register(b1)
{
    float3 formationEye;
    float formationIntensity;
    float3 formationForward;
    float formationResolution;
    float3 formationRightPerPixel;
    float formationCenterX;
    float3 formationUpPerPixel;
    float formationCenterY;
    float formationExposure;
    float formationPhotosphereFaceSize;
    float formationLimbDarkening;
    float formationDiskHalfHeight;
};

Texture3D<float4> formationCoefficients : register(t1);
Texture2D<float4> formationPhotosphere : register(t2);
SamplerState formationSampler : register(s0);

// Six directional cube charts match the CPU SurfaceMap packing and overlap.
float2 PhotosphereFaceUv(uint face, float3 direction)
{
    switch (face)
    {
        case 0u: return float2(-direction.z, -direction.y);
        case 1u: return float2(direction.z, -direction.y);
        case 2u: return float2(direction.x, direction.z);
        case 3u: return float2(direction.x, -direction.z);
        case 4u: return float2(direction.x, -direction.y);
        default: return float2(-direction.x, -direction.y);
    }
}

float3 PhotosphereColor(float3 direction)
{
    float3 magnitude = abs(direction);
    float dominant = max(magnitude.x, max(magnitude.y, magnitude.z));
    float faceSize = formationPhotosphereFaceSize;
    float pitch = faceSize + 4.0;
    float overlap = 2.0 / faceSize;
    float3 radiance = 0.0;
    float totalWeight = 0.0;
    [unroll]
    for (uint axis = 0u; axis < 3u; ++axis)
    {
        float blend = saturate((magnitude[axis] / dominant - (1.0 - overlap)) / overlap);
        if (blend > 0.0)
        {
            float weight = blend * blend * (3.0 - 2.0 * blend);
            uint face = 2u * axis + (direction[axis] < 0.0 ? 1u : 0u);
            float2 uv = PhotosphereFaceUv(face, direction) / magnitude[axis];
            float2 origin = float2(face % 3u, face / 3u) * pitch + 2.0;
            float2 texel = origin + (uv * 0.5 + 0.5) * faceSize;
            radiance += formationPhotosphere.SampleLevel(
                formationSampler, texel / (float2(3.0, 2.0) * pitch), 0.0).rgb * weight;
            totalWeight += weight;
        }
    }
    return radiance / totalWeight;
}

float4 PhotospherePixel(float4 screen : SV_Position) : SV_Target
{
    float2 offset = screen.xy - float2(formationCenterX, formationCenterY);
    float4 color = 0.0;
    const float2 offsets[4] = { float2(-0.25, -0.25), float2(0.25, -0.25),
        float2(-0.25, 0.25), float2(0.25, 0.25) };
    [unroll]
    for (uint tap = 0; tap < 4; ++tap)
    {
        float2 sampleOffset = offset + offsets[tap];
        float3 ray = normalize(formationForward + sampleOffset.x * formationRightPerPixel
            + sampleOffset.y * formationUpPerPixel);
        float along = dot(formationEye, ray);
        float determinant = along * along - (dot(formationEye, formationEye) - 1.0);
        if (determinant > 0.0)
        {
            float mu = sqrt(determinant);
            float distance = -along - mu;
            if (distance > 0.0)
            {
                float3 n = formationEye + ray * distance;
                float limb = 1.0 - formationLimbDarkening * (1.0 - saturate(mu));
                color += float4(PhotosphereColor(n) * limb, 1.0);
            }
        }
    }
    return color * 0.25 * float4(formationExposure.xxx, 1.0) * formationIntensity;
}

float4 FormationPixel(float4 screen : SV_Position) : SV_Target
{
    float2 offset = screen.xy - float2(formationCenterX, formationCenterY);
    float3 direction = normalize(formationForward
        + offset.x * formationRightPerPixel + offset.y * formationUpPerPixel);
    float entry = 0.0;
    float exit = 3.402823e+38;
    [unroll]
    for (uint axis = 0u; axis < 3u; ++axis)
    {
        if (abs(direction[axis]) < 1e-8)
        {
            if (abs(formationEye[axis]) > 1.0)
                return 0.0;
        }
        else
        {
            float first = (-1.0 - formationEye[axis]) / direction[axis];
            float second = (1.0 - formationEye[axis]) / direction[axis];
            entry = max(entry, min(first, second));
            exit = min(exit, max(first, second));
            if (entry >= exit)
                return 0.0;
        }
    }

    // The thin disk uses the middle half of the same volume texture. Split the
    // ray at both physical boundaries to sample that layer at its own spacing.
    const float diskGridCore = 0.5;
    float halfHeight = formationDiskHalfHeight;
    float4 breaks = float4(entry, exit, exit, exit);
    if (halfHeight > 0.0 && abs(direction.z) >= 1e-8)
    {
        float first = (-halfHeight - formationEye.z) / direction.z;
        float second = (halfHeight - formationEye.z) / direction.z;
        breaks.y = clamp(min(first, second), entry, exit);
        breaks.z = clamp(max(first, second), entry, exit);
    }

    float intervals = formationResolution - 1.0;
    float3 radiance = 0.0;
    float3 transmission = 1.0;
    const float3 extinction = float3(0.73, 1.0, 1.29);
    [loop]
    for (uint segment = 0u; segment < 3u; ++segment)
    {
        float start = breaks[segment];
        float span = breaks[segment + 1u] - start;
        if (span <= 0.0)
            continue;
        float midpointZ = formationEye.z + direction.z * (start + 0.5 * span);
        float vertical = 1.0;
        if (halfHeight > 0.0)
        {
            vertical = abs(midpointZ) <= halfHeight
                ? diskGridCore / halfHeight
                : (1.0 - diskGridCore) / (1.0 - halfHeight);
        }
        float density = sqrt(1.0 + (vertical * vertical - 1.0) * direction.z * direction.z);
        uint samples = uint(ceil(intervals * span * 0.68 * density));
        float spacing = span / float(max(samples, 1u));
        float3 stride = direction * spacing;
        float3 texturePosition = formationEye + direction * (start + 0.5 * spacing);
        if (halfHeight > 0.0)
        {
            float height = abs(texturePosition.z);
            float mapped = height <= halfHeight
                ? height * diskGridCore / halfHeight
                : diskGridCore + (height - halfHeight) * (1.0 - diskGridCore) / (1.0 - halfHeight);
            texturePosition.z = mapped * sign(texturePosition.z);
            stride.z *= vertical;
        }
        [loop]
        for (uint sampleIndex = 0u; sampleIndex < samples; ++sampleIndex)
        {
            float3 texel = (saturate(texturePosition * 0.5 + 0.5) * intervals + 0.5) / formationResolution;
            float4 medium = formationCoefficients.SampleLevel(formationSampler, texel, 0.0);
            float3 depth = spacing * medium.a * extinction;
            float3 attenuation = exp(-depth);
            float3 escape = lerp(1.0 - 0.5 * depth, (1.0 - attenuation) / max(depth, 1e-5),
                step(1e-5, depth));
            radiance += transmission * medium.rgb * spacing * escape;
            transmission *= attenuation;
            texturePosition += stride;
        }
    }
    float opacity = saturate(1.0 - (transmission.r + transmission.g + transmission.b) / 3.0);
    return float4(radiance * formationExposure, opacity) * formationIntensity;
}

cbuffer StudioSkyProjection : register(b2)
{
    float2 studioInverseFrame;
    float2 studioSkyPadding;
};

Texture2D<float4> studioSky : register(t3);

cbuffer StudioBlurProjection : register(b3)
{
    int2 studioBlurDirection;
    int2 studioBlurLastPixel;
};

float4 StudioBlurPixel(float4 screen : SV_Position) : SV_Target
{
    // Same normalized binomial kernel as the CPU, applied separately on both axes.
    static const float weights[9] = {
        1.0 / 256.0, 8.0 / 256.0, 28.0 / 256.0, 56.0 / 256.0, 70.0 / 256.0,
        56.0 / 256.0, 28.0 / 256.0, 8.0 / 256.0, 1.0 / 256.0
    };
    int2 center = int2(screen.xy);
    float4 light = 0.0;
    [unroll]
    for (int tap = 0; tap < 9; ++tap)
    {
        int2 position = clamp(center + (tap - 4) * studioBlurDirection, int2(0, 0), studioBlurLastPixel);
        light += weights[tap] * studioSky.Load(int3(position, 0));
    }
    return light;
}

float4 StudioSkyPixel(float4 screen : SV_Position) : SV_Target
{
    float2 uv = screen.xy * studioInverseFrame;
    float3 light = studioSky.SampleLevel(formationSampler, uv, 0.0).rgb;
    float peak = max(light.r, max(light.g, light.b));
    return float4(light * (0.16 / (1.0 + peak)), 0.0);
}

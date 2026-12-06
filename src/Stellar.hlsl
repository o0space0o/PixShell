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
    return squared;
}

// Keep this material in step with the software implementation in galaxy_texture.rs.
float3 GalaxyTexture(float2 p, uint surface, float detail, float minor)
{
    float x = p.x;
    float y = p.y;
    float r2 = x * x + y * y;
    if (r2 >= 9.0 && detail == 1.0)
        return 0.0;
    float r = sqrt(r2);
    float base = detail == 1.0 ? 0.0 : exp(-0.5 * r2) * (1.0 - detail);
    uint morphology = surface & 7u;
    uint subtype = (surface >> 28) & 3u;
    float concentration = 10.0 + ((surface >> 22) & 63u) * (11.0 / 64.0);
    float coreRadius = subtype == 1u && (morphology == 2u || morphology == 4u)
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
        uint count = ArmCount(subtype, surface >> 30);
        float winding = count * (1.0 - 0.13 * max(float(count) - 2.0, 0.0));
        float bend = r / (1.0 + 0.32 * r) * twist * winding;
        float sine, cosine;
        sincos(phase + hand * bend, sine, cosine);
        float2 harmonic = SpiralHarmonic(p, r2, count);
        float resolution = count > 2u
            ? 0.55 + 0.45 * CubicWeight((minor - count * 0.36) / 1.20) : 1.0;
        float angular = dot(harmonic, float2(cosine, sine)) * resolution;
        float acrossArm = dot(harmonic, float2(-sine, cosine)) * resolution;
        float ridge = max(0.50 + 0.50 * angular, 0.0);
        ridge = ridge * ridge * ridge;
        float pattern = subtype < 2u ? 1.0
            : subtype == 2u ? 0.33 + 1.54 * coarse * coarse + fineWeight * (fine - 0.5)
            : 0.43 + 0.78 * CubicWeight(0.52 + x * 0.74 * hand);
        float arms = CubicWeight(r * 1.8) * ridge * skew * pattern;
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
            color.rgb = GalaxyTexture(p, fragment.surface, fragment.axis.z, minor);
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
    float formationPadding;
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

    // Sample the same voxel centers and integrate the same local box as volume.rs.
    float span = exit - entry;
    float intervals = formationResolution - 1.0;
    uint samples = uint(ceil(intervals * span * 0.68));
    float spacing = span / float(max(samples, 1u));
    float3 stride = direction * spacing;
    float3 localPosition = formationEye + direction * (entry + 0.5 * spacing);
    float3 radiance = 0.0;
    float3 transmission = 1.0;
    const float3 extinction = float3(0.73, 1.0, 1.29);
    [loop]
    for (uint sampleIndex = 0u; sampleIndex < samples; ++sampleIndex)
    {
        float3 texel = (saturate(localPosition * 0.5 + 0.5) * intervals + 0.5) / formationResolution;
        float4 medium = formationCoefficients.SampleLevel(formationSampler, texel, 0.0);
        float3 depth = spacing * medium.a * extinction;
        float3 attenuation = exp(-depth);
        float3 escape = lerp(1.0 - 0.5 * depth, (1.0 - attenuation) / max(depth, 1e-5),
            step(1e-5, depth));
        radiance += transmission * medium.rgb * spacing * escape;
        transmission *= attenuation;
        localPosition += stride;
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

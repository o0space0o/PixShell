param(
    [string] $OutputDirectory,
    [switch] $IncludeCompanionPolicy
)

$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$webRoot = Join-Path $projectRoot 'Web'
$engineManifest = Join-Path $webRoot 'Engine/Cargo.toml'
$defaultField = Join-Path $projectRoot 'Assets/PixShell photographic deep field.deepfield.gz'
$release = Get-Content -LiteralPath (Join-Path $webRoot 'release.json') -Raw | ConvertFrom-Json

if ($release.product -cne 'PixShell Web' -or $release.version -notmatch '^\d+\.\d+\.\d+$') {
    throw 'The PixShell Web release marker is invalid.'
}

foreach ($manifest in @((Join-Path $projectRoot 'Cargo.toml'), $engineManifest)) {
    $version = [regex]::Match((Get-Content -LiteralPath $manifest -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
    if ($version -cne $release.version) {
        throw "The PixShell version in $manifest does not match the web release marker."
    }
}

if (-not $OutputDirectory) {
    $stamp = [DateTimeOffset]::UtcNow.ToString('yyyyMMddTHHmmssfffZ')
    $OutputDirectory = Join-Path $projectRoot "target/Web release/$($release.version)-$stamp"
}
$OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if (Test-Path -LiteralPath $OutputDirectory) {
    throw "Choose a new release directory. $OutputDirectory already exists."
}

$runtimeAssets = @(
    'Style.css', 'Studio style.css', 'App.js', 'Particle labels.js', 'Shortcuts.js', 'Engine worker.js',
    'Capture.js', 'Capture view.js', 'Video encoder.js', 'Formation studio.js', 'Deep field.js', 'Studio files.js'
)
$siteAssets = @('release.json', '_headers')
if ($IncludeCompanionPolicy) {
    $siteAssets += @('Privacy.html', 'Companion policy.css', 'Companion policy.js')
}
foreach ($asset in (@('index.html') + $siteAssets + $runtimeAssets)) {
    if (-not (Test-Path -LiteralPath (Join-Path $webRoot $asset) -PathType Leaf)) {
        throw "Missing release asset $asset."
    }
}
if (-not (Test-Path -LiteralPath $defaultField -PathType Leaf)) {
    throw "Missing the default PixShell Deep Field archive at $defaultField."
}

function New-DirectPanelEntry {
    param([string] $Markup, [string] $Entry, [string] $Title, [string] $Description, [string] $Heading)

    $changes = [ordered]@{
        '<html lang="en" data-entry="home">' = '<html lang="en" data-entry="' + $Entry + '" data-direct-page>'
        '<meta name="description" content="Explore the procedural PixShell universe in your browser.">' = '<meta name="description" content="' + $Description + '">'
        '<title>PixShell Web</title>' = '<title>' + $Title + ' | PixShell</title>'
        '<section class="panel library-panel" id="library-panel" aria-labelledby="library-title" hidden>' = '<section class="panel library-panel" id="library-panel" aria-labelledby="library-title">'
        '<h2 id="library-title" tabindex="-1" data-particle-text></h2>' = '<h1 id="library-title" tabindex="-1" data-particle-text>' + $Heading + '</h1>'
        ('<article id="' + $Entry + '-page" hidden>') = '<article id="' + $Entry + '-page">'
        '<div class="startup" id="startup">' = '<div class="startup" id="startup" hidden>'
    }
    foreach ($change in $changes.GetEnumerator()) {
        if (-not $Markup.Contains($change.Key)) {
            throw "The PixShell $Entry entry cannot select its shared markup at $($change.Key)."
        }
        $Markup = $Markup.Replace($change.Key, $change.Value)
    }
    return $Markup
}

# Direct entries share the app shell and open their content before flight starts.
$homePage = Get-Content -LiteralPath (Join-Path $webRoot 'index.html') -Raw
$pages = [ordered]@{
    'index.html' = $homePage
    'pixshell-privacy.html' = New-DirectPanelEntry $homePage 'privacy' 'Privacy' 'Privacy information for PixShell on Windows and the web.' 'PixShell privacy notice'
    'community.html' = New-DirectPanelEntry $homePage 'community' 'Community' 'Meet the PixShell community, share flights, report issues, and explore the source code.' 'PixShell community'
}

$engineTarget = Join-Path $webRoot 'Engine/target'
Push-Location (Split-Path -Parent $engineManifest)
try {
    cargo build --locked --release --target wasm32-unknown-unknown --target-dir $engineTarget
    if ($LASTEXITCODE -ne 0) {
        throw 'The PixShell Web assembly build failed.'
    }
    node 'Check engine.mjs'
    if ($LASTEXITCODE -ne 0) {
        throw 'The PixShell Web engine check failed.'
    }
} finally {
    Pop-Location
}

$wasm = Join-Path $engineTarget 'wasm32-unknown-unknown/release/pixshell_web.wasm'
$runtimeFiles = @($runtimeAssets | ForEach-Object { Join-Path $webRoot $_ }) + @($wasm)

# Keep the stylesheet, modules, worker and WASM from the same build.
# All entry pages use a new directory whenever any runtime file changes.
$assetHashes = (Get-FileHash -LiteralPath ($runtimeFiles + $defaultField) -Algorithm SHA256).Hash -join ''
$sha = [System.Security.Cryptography.SHA256]::Create()
try {
    $assetHash = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::ASCII.GetBytes($assetHashes))).Replace('-', '').ToLowerInvariant()
} finally {
    $sha.Dispose()
}
$runtimePath = "assets/$assetHash"
$runtimeDirectory = Join-Path $OutputDirectory $runtimePath
New-Item -ItemType Directory -Path $runtimeDirectory | Out-Null
foreach ($asset in $siteAssets) {
    $assetFile = Join-Path $webRoot $asset
    if ($asset -eq '_headers') {
        $headers = Get-Content -LiteralPath $assetFile -Raw
        $cachePattern = '/assets/:build_fingerprint/*'
        if (-not $headers.Contains($cachePattern)) {
            throw 'The PixShell asset cache rule must target the fingerprinted build directory.'
        }
        Set-Content -LiteralPath (Join-Path $OutputDirectory $asset) -Value $headers.Replace($cachePattern, "/$runtimePath/*").TrimEnd() -Encoding utf8
    } else {
        Copy-Item -LiteralPath $assetFile -Destination $OutputDirectory
    }
}
Copy-Item -LiteralPath $runtimeFiles -Destination $runtimeDirectory
Copy-Item -LiteralPath $defaultField -Destination (Join-Path $runtimeDirectory 'default-deep-field.gz')
foreach ($page in $pages.GetEnumerator()) {
    $markup = $page.Value
    foreach ($entryAsset in @('Style.css', 'Studio style.css', 'App.js')) {
        $attributeValue = '"./' + $entryAsset + '"'
        if (-not $markup.Contains($attributeValue)) {
            throw "The PixShell page $($page.Key) cannot find its entry asset $entryAsset."
        }
        $assetUrl = '"./' + $runtimePath + '/' + $entryAsset + '"'
        $markup = $markup.Replace($attributeValue, $assetUrl)
    }
    Set-Content -LiteralPath (Join-Path $OutputDirectory $page.Key) -Value $markup -Encoding utf8
}
Write-Output $OutputDirectory

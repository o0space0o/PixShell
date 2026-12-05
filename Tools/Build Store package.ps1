[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidatePattern('\A[a-zA-Z0-9][a-zA-Z0-9.-]{2,49}\z')]
    [string] $IdentityName,

    [Parameter(Mandatory)]
    [ValidateLength(1, 8192)]
    [string] $Publisher,

    [Parameter(Mandatory)]
    [ValidateLength(1, 256)]
    [string] $PublisherDisplayName,

    [Parameter(Mandatory)]
    [string] $PackageVersion,

    [string] $PreviousPackageVersion,

    [ValidatePattern('\A[a-zA-Z][a-zA-Z0-9]*(\.[a-zA-Z][a-zA-Z0-9]*)*\z')]
    [ValidateLength(1, 64)]
    [string] $ApplicationId = 'App',

    [string] $CargoPath,
    [string] $MakeAppxPath,

    [switch] $EnableLiveWeb
)

$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$storeRoot = Join-Path $projectRoot 'Store'

function Read-PackageVersion([string] $Text) {
    if ($Text -notmatch '\A(0|[1-9][0-9]{0,4})(\.(0|[1-9][0-9]{0,4})){3}\z') {
        throw 'Use a four-part Store package version with numeric components.'
    }
    $number = [version] $Text
    if ($number.Major -lt 1 -or ($Text.Split('.') | Where-Object { [int] $_ -gt 65535 })) {
        throw 'The first Store version component must be nonzero and all components must fit 16 bits.'
    }
    return $number
}

function Find-MakeAppx {
    $sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
    $hostArchitecture = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
    $directories = Get-ChildItem -LiteralPath $sdk -Directory | Where-Object Name -Match '^\d+\.\d+\.\d+\.\d+$'
    foreach ($directory in ($directories | Sort-Object -Property { [version] $_.Name } -Descending)) {
        $candidate = Join-Path $directory.FullName "$hostArchitecture/makeappx.exe"
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return $candidate
        }
    }
    throw 'Install the Windows SDK MakeAppx tool for this host or supply -MakeAppxPath.'
}

function Invoke-VerifiedCommand([string] $Executable, [string[]] $Arguments, [string] $Operation) {
    & $Executable @Arguments | Out-Host
    if ($LASTEXITCODE -ne 0) {
        throw "$Operation failed with exit code $LASTEXITCODE."
    }
}

function Assert-PayloadArchitecture([string] $Path, [uint16] $Machine) {
    $stream = [System.IO.File]::OpenRead($Path)
    $reader = [System.IO.BinaryReader]::new($stream)
    try {
        if ($reader.ReadUInt16() -ne 0x5a4d) {
            throw 'The package executable lacks a DOS header.'
        }
        $stream.Position = 0x3c
        $stream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x00004550 -or $reader.ReadUInt16() -ne $Machine) {
            throw 'The package executable does not have the requested Windows processor architecture.'
        }
    } finally {
        $reader.Dispose()
    }
}

function Copy-DependencyNotices([string] $Directory) {
    $metadataText = & $CargoPath metadata --locked --format-version 1 --manifest-path (Join-Path $projectRoot 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) {
        throw 'Cargo could not read the pinned dependency metadata.'
    }
    $metadata = ($metadataText -join "`n") | ConvertFrom-Json
    Copy-Item -LiteralPath (Join-Path $storeRoot 'Third-party notices') -Destination $Directory -Recurse
    $components = foreach ($dependency in ($metadata.packages | Where-Object source | Sort-Object Name,Version)) {
        $crate = Split-Path -Parent $dependency.manifest_path
        $notices = @(Get-ChildItem -LiteralPath $crate -File | Where-Object Name -Match '^(LICEN[CS]E|COPYRIGHT|NOTICE)([-_.].*)?$')
        if ($dependency.license_file) {
            $licensePath = [System.IO.Path]::Combine($crate, $dependency.license_file)
            $notices += Get-Item -LiteralPath $licensePath
        }
        if ($notices.Count) {
            $component = Join-Path $Directory "$($dependency.name)-$($dependency.version)"
            New-Item -ItemType Directory -Path $component | Out-Null
            $notices | Sort-Object FullName -Unique | Copy-Item -Destination $component
        }
        "$($dependency.name) $($dependency.version)  $($dependency.license)"
    }
    Set-Content -LiteralPath (Join-Path $Directory 'Component versions.txt') -Value $components -Encoding utf8
}

$version = Read-PackageVersion $PackageVersion
if ($version.Revision -ne 0) {
    throw 'Leave the fourth component of the submitted Store package version at 0.'
}
if ($PreviousPackageVersion -and $version -le (Read-PackageVersion $PreviousPackageVersion)) {
    throw 'The new Store package version must be higher than the previous Store version.'
}
foreach ($text in @($Publisher, $PublisherDisplayName)) {
    if ([string]::IsNullOrWhiteSpace($text) -or $text.Trim() -cne $text -or $text -match '[\x00-\x1f\x7f]') {
        throw 'Copy the publisher and publisher display name exactly from Partner Center.'
    }
}
$null = [System.Security.Cryptography.X509Certificates.X500DistinguishedName]::new($Publisher)

if (!$CargoPath) {
    $CargoPath = (Get-Command cargo -CommandType Application).Source
}
if (!$MakeAppxPath) {
    $MakeAppxPath = Find-MakeAppx
}
foreach ($tool in @($CargoPath, $MakeAppxPath)) {
    if (!(Test-Path -LiteralPath $tool -PathType Leaf)) {
        throw "The tool could not be found at $tool."
    }
}

$targets = @(
    @{ Architecture = 'arm64'; Triple = 'aarch64-pc-windows-msvc'; Machine = 0xaa64 },
    @{ Architecture = 'x64'; Triple = 'x86_64-pc-windows-msvc'; Machine = 0x8664 }
)
$cargoTarget = Join-Path $projectRoot 'target'
$stamp = [DateTimeOffset]::UtcNow.ToString('yyyyMMddTHHmmssfffZ')
$output = Join-Path $cargoTarget "Store/$PackageVersion-$stamp"
$packages = Join-Path $output 'Packages'
$icons = Join-Path $output 'Icons'
$notices = Join-Path $output 'Notices'
New-Item -ItemType Directory -Path $packages | Out-Null
& (Join-Path $storeRoot 'New Store icons.ps1') -Destination $icons
Copy-DependencyNotices $notices

$previousLiveUrl = [Environment]::GetEnvironmentVariable('PIXSHELL_LIVE_URL', 'Process')
$liveUrl = if ($EnableLiveWeb) { 'https://o0space0o.app/' } else { $null }
[Environment]::SetEnvironmentVariable('PIXSHELL_LIVE_URL', $liveUrl, 'Process')
try {
    foreach ($target in $targets) {
        Invoke-VerifiedCommand $CargoPath @(
            'build', '--locked', '--release', '--manifest-path', (Join-Path $projectRoot 'Cargo.toml'),
            '--target', $target.Triple, '--target-dir', $cargoTarget
        ) "PixShell $($target.Architecture) release build"

        $payload = Join-Path $output "Stage/$($target.Architecture)"
        New-Item -ItemType Directory -Path $payload | Out-Null
        $binary = Join-Path $cargoTarget "$($target.Triple)/release/pixshell.exe"
        Assert-PayloadArchitecture $binary $target.Machine
        Copy-Item -LiteralPath $binary, (Join-Path $projectRoot 'COPYRIGHT.md') -Destination $payload
        Copy-Item -LiteralPath $icons -Destination (Join-Path $payload 'Assets') -Recurse
        Copy-Item -LiteralPath $notices -Destination (Join-Path $payload 'Third-party notices') -Recurse

        [xml] $manifest = Get-Content -LiteralPath (Join-Path $storeRoot 'AppxManifest.xml') -Raw
        $manifest.Package.Identity.SetAttribute('Name', $IdentityName)
        $manifest.Package.Identity.SetAttribute('Publisher', $Publisher)
        $manifest.Package.Identity.SetAttribute('Version', $PackageVersion)
        $manifest.Package.Identity.SetAttribute('ProcessorArchitecture', $target.Architecture)
        $manifest.Package.Properties.SelectSingleNode('*[local-name()="PublisherDisplayName"]').InnerText = $PublisherDisplayName
        $manifest.Package.Applications.Application.SetAttribute('Id', $ApplicationId)
        $manifest.Save((Join-Path $payload 'AppxManifest.xml'))

        $package = Join-Path $packages "PixShell-$($target.Architecture).msix"
        Invoke-VerifiedCommand $MakeAppxPath @('pack', '/d', $payload, '/p', $package) "$($target.Architecture) MSIX packaging"
    }
} finally {
    [Environment]::SetEnvironmentVariable('PIXSHELL_LIVE_URL', $previousLiveUrl, 'Process')
}

$bundle = Join-Path $output "PixShell-$PackageVersion.msixbundle"
Invoke-VerifiedCommand $MakeAppxPath @('bundle', '/d', $packages, '/p', $bundle, '/bv', $PackageVersion) 'MSIX bundling'

$unbundled = Join-Path $output 'Verification'
Invoke-VerifiedCommand $MakeAppxPath @('unbundle', '/p', $bundle, '/d', $unbundled) 'MSIX bundle verification'
[xml] $bundleManifest = Get-Content -LiteralPath (Join-Path $unbundled 'AppxMetadata/AppxBundleManifest.xml') -Raw
if ($bundleManifest.Bundle.Identity.Name -cne $IdentityName -or
    $bundleManifest.Bundle.Identity.Publisher -cne $Publisher -or
    $bundleManifest.Bundle.Identity.Version -cne $PackageVersion -or
    @($bundleManifest.Bundle.Packages.Package).Count -ne $targets.Count) {
    throw 'The MSIX bundle identity or package count does not match the build inputs.'
}

foreach ($target in $targets) {
    $architecture = $target.Architecture
    $entry = $bundleManifest.Bundle.Packages.Package | Where-Object { $_.Architecture -ceq $architecture }
    if (@($entry).Count -ne 1 -or $entry.FileName -cne "PixShell-$architecture.msix") {
        throw "The bundle must contain exactly one $architecture application package."
    }
    $unpacked = Join-Path $unbundled $architecture
    $package = Join-Path $unbundled $entry.FileName
    Invoke-VerifiedCommand $MakeAppxPath @('unpack', '/p', $package, '/d', $unpacked) "$architecture package verification"
    [xml] $verified = Get-Content -LiteralPath (Join-Path $unpacked 'AppxManifest.xml') -Raw
    $app = $verified.Package.Applications.Application
    if ($verified.Package.Identity.Name -cne $IdentityName -or
        $verified.Package.Identity.Publisher -cne $Publisher -or
        $verified.Package.Identity.Version -cne $PackageVersion -or
        $verified.Package.Identity.ProcessorArchitecture -cne $architecture -or
        $verified.Package.Properties.PublisherDisplayName -cne $PublisherDisplayName -or
        $app.Id -cne $ApplicationId -or $app.Executable -cne 'pixshell.exe') {
        throw "The $architecture application manifest does not match the build inputs."
    }
    $dependency = $verified.Package.Dependencies.PackageDependency
    $device = $verified.Package.Dependencies.TargetDeviceFamily
    if ($dependency.Name -cne 'Microsoft.VCLibs.140.00.UWPDesktop' -or
        $device.Name -cne 'Windows.Desktop' -or $device.MinVersion -cne '10.0.22621.0' -or
        $verified.Package.Capabilities.Capability.Name -cne 'runFullTrust') {
        throw "The $architecture package has unexpected Windows, runtime, or application capability settings."
    }
    foreach ($asset in (Get-ChildItem -LiteralPath $icons -File)) {
        $actualIcon = Join-Path $unpacked "Assets/$($asset.Name)"
        if ((Get-FileHash -LiteralPath $actualIcon).Hash -cne (Get-FileHash -LiteralPath $asset.FullName).Hash) {
            throw "The bundled $architecture logo differs from the generated artwork."
        }
    }
    $binary = Join-Path $unpacked $app.Executable
    Assert-PayloadArchitecture $binary $target.Machine
    $expectedBinary = Join-Path $output "Stage/$architecture/pixshell.exe"
    if ((Get-FileHash -LiteralPath $binary).Hash -cne (Get-FileHash -LiteralPath $expectedBinary).Hash) {
        throw "The bundled $architecture executable differs from the staged build."
    }
    Write-Host "Verified $architecture package, application manifest, and executable."
}

Write-Output $bundle

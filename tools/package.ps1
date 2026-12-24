<#
.SYNOPSIS
Makes the files of a release: the setup, a ZIP, and their checksums.

.EXAMPLE
tools\engine.ps1 -To build\engine
tools\package.ps1 -Engine build\engine
#>
param(
    # The folder that tools\engine.ps1 has filled.
    [Parameter(Mandatory)] [string] $Engine,
    # The folder `dist` of the project, if nothing else is said.
    [string] $To,
    # Where the sources of we-layerd are, for the list of its libraries.
    [string] $EngineSources = (Join-Path ([IO.Path]::GetTempPath()) 'lite-engine-scenes\we-layerd')
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (-not $To) { $To = Join-Path $root 'dist' }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }

function Invoke-Tool([string] $Program) {
    & $Program @args
    if ($LASTEXITCODE) { throw "$Program $args ended with $LASTEXITCODE." }
}

# Every library that ends up in one of the programs, once.
function Get-Libraries([string] $Folder) {
    Push-Location -LiteralPath $Folder
    try {
        $all = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
        if ($LASTEXITCODE) { throw "The libraries of $Folder cannot be listed." }
    } finally { Pop-Location }
    $all.packages | Where-Object source | ForEach-Object {
        '{0} {1}  |  {2}  |  {3}' -f $_.name, $_.version, $(if ($_.license) { $_.license } else { "see $($_.license_file)" }), $_.repository
    }
}

$names = 'we-layerd.exe', 'we-workshop-helper.exe', 'wallpaper-engine-renderer.dll', 'dxcompiler.dll', 'dxil.dll'
foreach ($name in $names) {
    if (-not (Test-Path -LiteralPath (Join-Path $Engine $name))) { throw "$name is missing in $Engine. tools\engine.ps1 makes it." }
}

Push-Location -LiteralPath $root
try {
    Invoke-Tool cargo build --release --locked --package lite-engine
    $version = ((cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json).packages | Where-Object name -eq 'lite-engine').version

    $null = New-Item -ItemType Directory -Force $To
    $stage = Join-Path $To 'Lite Engine'
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    $null = New-Item -ItemType Directory -Force (Join-Path $stage 'engine')
    Copy-Item -LiteralPath (Join-Path $target 'release\LiteEngine.exe') -Destination $stage
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $stage 'LICENSE.txt')
    Copy-Item -LiteralPath (Join-Path $root 'packaging\NOTICES.md') -Destination (Join-Path $stage 'NOTICES.md')
    foreach ($name in $names) { Copy-Item -LiteralPath (Join-Path $Engine $name) -Destination (Join-Path $stage 'engine') }
    $libraries = @(Get-Libraries $root) + @(Get-Libraries $EngineSources) | Sort-Object -Unique
    [IO.File]::WriteAllLines((Join-Path $stage 'LIBRARIES.txt'), $libraries)

    $bundle = Join-Path $To 'bundle'
    Invoke-Tool cargo run --release --locked --quiet --package lite-setup --example pack -- $stage $bundle
    $env:LITE_ENGINE_BUNDLE = $bundle
    try { Invoke-Tool cargo build --release --locked --package lite-setup } finally { $env:LITE_ENGINE_BUNDLE = $null }
    $setup = Join-Path $To "LiteEngine-$version-Setup.exe"
    Copy-Item -LiteralPath (Join-Path $target 'release\LiteEngineSetup.exe') -Destination $setup -Force
    Remove-Item -LiteralPath $bundle

    $zip = Join-Path $To "LiteEngine-$version.zip"
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, $zip, 'Optimal', $true)
    Remove-Item -LiteralPath $stage -Recurse -Force

    $sums = foreach ($file in $setup, $zip) { '{0}  {1}' -f (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLower(), (Split-Path $file -Leaf) }
    # With the line ends that `sha256sum -c` wants.
    [IO.File]::WriteAllText((Join-Path $To 'SHA256SUMS.txt'), ($sums -join "`n") + "`n")
    Get-Item -LiteralPath $setup, $zip | Select-Object Name, Length
} finally { Pop-Location }

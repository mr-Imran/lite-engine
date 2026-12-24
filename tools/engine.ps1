<#
.SYNOPSIS
Builds the program for scenes and web pages, and gets the libraries it needs.

.DESCRIPTION
Puts everything into the folder -To. It needs git, Rust and the build tools of Visual Studio.
See engine\README.md for what comes from where.
#>
param(
    [Parameter(Mandatory)] [string] $To,
    # Where the sources and the release are kept, so that a second time is quick.
    [string] $Work = (Join-Path ([IO.Path]::GetTempPath()) 'lite-engine-scenes')
)
$ErrorActionPreference = 'Stop'
$repository = 'https://github.com/Aromatic05/we-layerd'
$commit = '2000d026b07dba07af7055f49ed1f7cc42f69c6d'
$release = "$repository/releases/download/v0.3.1"
$archiveSum = '0740ad2bf92656713981ba125806765e2633bdbbeaa98fc665f8c3021b4f65e4'
$own = Join-Path (Split-Path $PSScriptRoot) 'engine'

function Invoke-Tool([string] $Program) {
    & $Program @args
    if ($LASTEXITCODE) { throw "$Program $args ended with $LASTEXITCODE." }
}
function Test-Sum([string] $File, [string] $Sum) {
    (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash -eq $Sum
}

$null = New-Item -ItemType Directory -Force $To, $Work
$sources = Join-Path $Work 'we-layerd'
if (-not (Test-Path -LiteralPath (Join-Path $sources '.git'))) {
    Invoke-Tool git init --quiet $sources
    Invoke-Tool git -C $sources remote add origin $repository
}
# The patch has the ends of lines that are in the repository.
Invoke-Tool git -C $sources config core.autocrlf false
Invoke-Tool git -C $sources fetch --quiet --depth 1 origin $commit
Invoke-Tool git -C $sources checkout --quiet --force $commit
Invoke-Tool git -C $sources apply --whitespace=nowarn (Join-Path $own 'lite-engine.patch')

$target = Join-Path $Work 'target'
Push-Location -LiteralPath $sources
try {
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    Invoke-Tool cargo build --release --locked --target-dir $target --package we-layerd --bin we-layerd
    Invoke-Tool cargo build --release --locked --target-dir $target --package we-workshop --bin we-workshop-helper
} finally {
    $env:RUSTFLAGS = $null
    Pop-Location
}
foreach ($name in 'we-layerd.exe', 'we-workshop-helper.exe') {
    Copy-Item -LiteralPath (Join-Path $target "release\$name") -Destination $To -Force
}

$archive = Join-Path $Work 'we-layerd-0.3.1.zip'
if (-not (Test-Path -LiteralPath $archive) -or -not (Test-Sum $archive $archiveSum)) {
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
    Invoke-WebRequest -UseBasicParsing "$release/we-layerd-0.3.1-windows-x64.zip" -OutFile $archive
    if (-not (Test-Sum $archive $archiveSum)) { throw 'The release of we-layerd is not the one that is expected.' }
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead($archive)
try {
    foreach ($line in Get-Content -LiteralPath (Join-Path $own 'SHA256SUMS.txt')) {
        $sum, $name = $line -split '\s+', 2
        $entry = @($zip.Entries | Where-Object Name -eq $name)[0]
        if (-not $entry) { throw "$name is not in the release." }
        $file = Join-Path $To $name
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $file, $true)
        if (-not (Test-Sum $file $sum)) { throw "$name is not the one that is expected." }
    }
} finally { $zip.Dispose() }
Copy-Item -LiteralPath (Join-Path $sources 'LICENSE') -Destination (Join-Path $To 'LICENSE.txt') -Force
Get-ChildItem -LiteralPath $To | Select-Object Name, Length

<#
Gets the two helper programs that go into kittiwake.exe. Run it once before
the first `cargo build`.

  bin\ocellus.exe  The Ocellus program, downloaded from its GitHub release
                   and checked against the checksum below.
  bin\cheep.exe    Built from cheep\: the Cheep model's helper, on the
                   Shearwater engine. Takes a few minutes.

  -OcellusSource <folder>  Build Ocellus from a checkout of
                           github.com/sealresearch/ocellus instead.
#>
param([string]$OcellusSource)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$root = Split-Path -Parent $PSScriptRoot
$bin = Join-Path $root 'bin'
New-Item -ItemType Directory -Force $bin | Out-Null

$ocellusVersion = '0.2.0'
$ocellusSha256 = 'ED78EF91D0284BF7156A25930A62BCE514DB86D9239156CF3DFC4326E5EEB039'

if ($OcellusSource) {
    Push-Location (Join-Path $OcellusSource 'engine')
    try {
        cargo build --release --locked
        if ($LASTEXITCODE) { throw 'Building Ocellus failed.' }
    } finally { Pop-Location }
    Copy-Item (Join-Path $OcellusSource 'engine\target\release\ocellus.exe') $bin -Force
} else {
    $name = "ocellus-$ocellusVersion-windows-x64"
    $zip = Join-Path ([IO.Path]::GetTempPath()) "$name.zip"
    $url = "https://github.com/sealresearch/ocellus/releases/download/v$ocellusVersion/$name.zip"
    Invoke-WebRequest $url -OutFile $zip -UseBasicParsing
    if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $ocellusSha256) {
        throw "$name.zip doesn't match its checksum."
    }
    $unpacked = Join-Path ([IO.Path]::GetTempPath()) $name
    Expand-Archive $zip $unpacked -Force
    Copy-Item (Join-Path $unpacked 'ocellus.exe') $bin -Force
}

Push-Location (Join-Path $root 'cheep')
try {
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'Building the Cheep helper failed.' }
} finally { Pop-Location }
Copy-Item (Join-Path $root 'cheep\target\release\cheep.exe') $bin -Force

Write-Host 'bin\ocellus.exe and bin\cheep.exe are ready.'

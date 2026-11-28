# Fetches the pinned PDFium build used by pdfium-render (feature pdfium_8125).
# Verifies the archive against the SHA-256 published by GitHub before extracting.
$ErrorActionPreference = 'Stop'
$Version = 'chromium/8125'
$Sha256  = '9a964261760cff52570aabf038ab346d3a5034dd8b30d0d5fe8861235d356b8b'
$Url     = "https://github.com/bblanchon/pdfium-binaries/releases/download/$Version/pdfium-win-x64.tgz"
$Dest    = Join-Path $PSScriptRoot '..\third_party\pdfium'

if ((Test-Path (Join-Path $Dest 'pdfium.dll')) -and (Test-Path (Join-Path $Dest 'licenses\pdfium.txt'))) { Write-Host "PDFium already present in $Dest"; exit 0 }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("pdfium-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    $archive = Join-Path $tmp 'pdfium.tgz'
    Invoke-WebRequest -Uri $Url -OutFile $archive -UseBasicParsing
    $actual = (Get-FileHash $archive -Algorithm SHA256).Hash.ToLower()
    if ($actual -ne $Sha256) { throw "Checksum mismatch: expected $Sha256, got $actual" }
    tar -xzf $archive -C $tmp bin/pdfium.dll LICENSE licenses
    if ($LASTEXITCODE -ne 0) { throw "tar failed" }
    New-Item -ItemType Directory -Force -Path $Dest | Out-Null
    Copy-Item (Join-Path $tmp 'bin\pdfium.dll') $Dest -Force
    Copy-Item (Join-Path $tmp 'LICENSE') (Join-Path $Dest 'LICENSE-pdfium.txt')
    Copy-Item (Join-Path $tmp 'licenses') $Dest -Recurse -Force
    Set-Content -Path (Join-Path $Dest 'VERSION.txt') -Value "$Version sha256:$Sha256" -Encoding utf8
    Write-Host "PDFium $Version installed to $Dest"
} finally {
    Remove-Item -Recurse -Force $tmp
}

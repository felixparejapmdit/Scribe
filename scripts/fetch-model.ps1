# Fetches the built-in handwriting model bundled with Scribe: microsoft/trocr-base-handwritten (MIT licence)
# at a pinned revision, and writes its Scribe manifest (model.json). Every file is checked against the
# SHA-256 below; files already present with the right checksum are not downloaded again (about 1.3 GB).
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # the progress bar slows Invoke-WebRequest badly on Windows PowerShell 5.1
$Repo     = 'microsoft/trocr-base-handwritten'
$Revision = 'eaacaf452b06415df8f10bb6fad3a4c11e609406'
$Files = [ordered]@{
    'config.json'              = '4c779f24e063c437c3dafd5b2e6c9f59f2fa2bd1dbb4ae6a30153bbbbf19e647'
    'generation_config.json'   = '41149cdcffec4d657f32dfcddd9b208037f01286c9e07945c724908c58ed0193'
    'preprocessor_config.json' = '2fcc0da9466ee00be0403b26027373039e032820ebac409e207b32e52e52119d'
    'vocab.json'               = '06b4d46c8e752d410213d9548eb27a54db70fda0319b6271fb8d59dead5e1cab'
    'model.safetensors'        = '25a40cddc7e6120140a3d5b9e3dd3878a92ada7b4f312953ab22edc19c2a5acc'
}
$Dest = Join-Path $PSScriptRoot '..\third_party\trocr-base-handwritten'
New-Item -ItemType Directory -Force -Path $Dest | Out-Null

foreach ($name in $Files.Keys) {
    $path = Join-Path $Dest $name
    if ((Test-Path $path) -and (Get-FileHash $path -Algorithm SHA256).Hash.ToLower() -eq $Files[$name]) { continue }
    $partial = "$path.partial"
    Write-Host "Downloading $name"
    Invoke-WebRequest -Uri "https://huggingface.co/$Repo/resolve/$Revision/$name" -OutFile $partial -UseBasicParsing
    $actual = (Get-FileHash $partial -Algorithm SHA256).Hash.ToLower()
    if ($actual -ne $Files[$name]) { Remove-Item $partial; throw "Checksum mismatch for ${name}: expected $($Files[$name]), got $actual" }
    Move-Item $partial $path -Force
}

$manifest = [ordered]@{
    format          = 'scribe-model/1'
    id              = 'builtin-trocr-base-handwritten'
    architecture    = 'trocr-vision-encoder-decoder'
    base            = $Repo
    base_revision   = $Revision
    snapshot_sha256 = 'none'
    synthetic_data  = $false
    training        = [ordered]@{ note = "Microsoft's published weights; not fine-tuned on any Scribe data" }
    runtime         = [ordered]@{ engine = 'candle'; max_new_tokens = 128; decoding = 'greedy' }
    files           = $Files
}
# WriteAllText writes UTF-8 without a BOM, which the Rust JSON reader requires.
[IO.File]::WriteAllText((Join-Path (Resolve-Path $Dest) 'model.json'), ($manifest | ConvertTo-Json -Depth 4))
Write-Host "Built-in model $Repo@$Revision ready in $Dest"

# Build the portable Windows distribution. Run with PowerShell 7 on a native MSVC host.
#Requires -Version 7.0
param([string] $GameplayAssets)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
Push-Location -LiteralPath $root
try {
    $target = ((rustc -vV | Select-String '^host: (\S+)$').Matches.Groups[1].Value)
    if ($target -notmatch '^(x86_64|aarch64|i686)-pc-windows-msvc$') {
        throw 'Run the Windows packager with a Windows MSVC Rust toolchain.'
    }
    $arch = @{ x86_64 = 'x64'; aarch64 = 'arm64'; i686 = 'x86' }[$Matches[1]]
    # An explicit target keeps the static CRT flags off build scripts and procedural macros.
    cargo build --locked --release --package arco --target $target --config "target.$target.rustflags=['-C','target-feature=+crt-static']"
    if ($LASTEXITCODE) { throw 'Cargo release build failed.' }

    $metadataJson = cargo metadata --locked --format-version 1 --filter-platform $target
    if ($LASTEXITCODE) { throw 'Could not read Cargo metadata.' }
    $metadata = $metadataJson | ConvertFrom-Json
    $deps = cargo tree --locked --package arco --target $target --edges normal --prefix none --format '{p}'
    if ($LASTEXITCODE) { throw 'Could not read runtime dependency information.' }
    $used = @{}
    foreach ($line in $deps) {
        if ($line -match '^(\S+) v(\S+)') { $used[$Matches[1] + ' ' + $Matches[2]] = $true }
    }

    $dist = Join-Path $root 'dist'
    $app = Join-Path $dist 'Arco'
    $data = Join-Path $app 'Arco_Data'
    $defaultFolders = @('Background', 'Skin', 'Tool')
    [IO.Directory]::CreateDirectory($data) | Out-Null
    foreach ($folder in $defaultFolders) {
        [IO.Directory]::CreateDirectory((Join-Path $app $folder)) | Out-Null
    }
    # An explicit assets directory opts this build into a portable gameplay skin.
    $skinFiles = @()
    if ($GameplayAssets) {
        $skinFiles = @(
            'audio/tap.wav', 'audio/arc.wav'
            'img/1080/arc_cap.png', 'img/1080/skylabel.png', 'img/air_input.png'
            'img/arc_body.png', 'img/arc_body_hi.png', 'img/arr.png'
            'img/grey.png', 'img/height_indicator.png', 'img/note.png'
            'img/note_dark.png', 'img/note_hold.png', 'img/note_hold_dark.png'
            'img/note_hold_dark_hi.png', 'img/note_hold_hi.png', 'img/track.png'
            'img/track_colorless.png', 'img/track_critical_extra_dark.png', 'img/track_critical_extra_light.png'
            'img/track_critical_line.png', 'img/track_critical_line_colorless.png', 'img/track_dark.png'
            'img/track_extralane_dark.png', 'img/track_extralane_light.png', 'img/track_lane_divider.png'
            'models/sfx_d.mtl', 'models/sfx_d.obj', 'models/sfx_d_core.jpg'
            'models/sfx_d_note.jpg', 'models/sfx_l.mtl', 'models/sfx_l.obj'
            'models/sfx_l_core.jpg', 'models/sfx_l_note.jpg', 'models/tap_d.png'
            'models/tap_l.png', 'particle/note_colorless.png', 'particle/note_conflict.png'
            'particle/note_light.png', 'particle/note_sfx.png', 'particle/particle_arc.png'
        )
        foreach ($name in $skinFiles) {
            $source = Join-Path $GameplayAssets $name
            $destination = Join-Path $app "Skin/$name"
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination)) | Out-Null
            Copy-Item -LiteralPath $source -Destination $destination -Force
        }
    }
    Copy-Item -LiteralPath (Join-Path $metadata.target_directory "$target/release/arco.exe") -Destination (Join-Path $app 'Arco.exe') -Force
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $data 'LICENSE.txt') -Force

    $notices = [Text.StringBuilder]::new()
    function Add-Notice($label, $file) {
        [void]$notices.AppendLine("`n===== $label =====`n")
        [void]$notices.AppendLine([IO.File]::ReadAllText($file))
    }
    Add-Notice 'Desktop font sources and checksums' (Join-Path $root 'assets/fonts/README.md')
    Add-Notice 'Inter' (Join-Path $root 'assets/fonts/OFL-Inter.txt')
    Add-Notice 'IBM Plex Sans SC / TC / JP' (Join-Path $root 'assets/fonts/OFL-IBMPlex.txt')
    Add-Notice 'Song info HUD fallback' (Join-Path $root 'assets/hud/NOTICE.txt')
    $skin = Join-Path $root 'assets/skins/Arco'
    foreach ($file in 'README.md', 'LICENSE', 'LICENSE.texture', 'Fonts/OFL-Exo.txt', 'Fonts/OFL-NotoSans.txt', 'Icon/LICENSE-MDI.txt', 'Icon/LICENSE-Apache-2.0.txt') {
        Add-Notice "Skin/$file" (Join-Path $skin $file)
    }
    foreach ($package in ($metadata.packages | Sort-Object name, version)) {
        $key = "$($package.name) $($package.version)"
        if (!$package.source -or !$used.ContainsKey($key)) { continue }
        [void]$notices.AppendLine("`n===== $key =====`n$($package.license)`n$($package.repository)")
        $source = Split-Path -Parent $package.manifest_path
        $files = @(Get-ChildItem -LiteralPath $source -File | Where-Object { $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE)([.\-_]|$)' })
        if ($package.license_file) { $files += Get-Item -LiteralPath (Join-Path $source $package.license_file) }
        foreach ($file in ($files | Sort-Object FullName -Unique)) { Add-Notice "$key / $($file.Name)" $file.FullName }
    }
    [IO.File]::WriteAllText((Join-Path $data 'ThirdPartyNotices.txt'), $notices.ToString())

    # Archive only shipped files, even if this unpacked copy has user skins or backgrounds.
    $zipPath = Join-Path $dist "Arco-windows-$arch.zip"
    $tempZip = Join-Path $dist ([IO.Path]::GetRandomFileName())
    try {
        $archive = [IO.Compression.ZipFile]::Open($tempZip, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($folder in $defaultFolders) {
                [void]$archive.CreateEntry("Arco/$folder/")
            }
            foreach ($name in $skinFiles) {
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $app "Skin/$name"), "Arco/Skin/$name")
            }
            foreach ($name in 'Arco.exe', 'Arco_Data/LICENSE.txt', 'Arco_Data/ThirdPartyNotices.txt') {
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $app $name), "Arco/$name")
            }
        } finally { $archive.Dispose() }
        [IO.File]::Move($tempZip, $zipPath, $true)
    } finally {
        if ([IO.File]::Exists($tempZip)) { [IO.File]::Delete($tempZip) }
    }
    Write-Output (Join-Path $app 'Arco.exe'), $zipPath
} finally { Pop-Location }

$ErrorActionPreference = 'Stop'
$metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$version = ($metadata.packages | Where-Object name -eq 'rf-app').version
if ($version -notmatch '-') { throw "Expected a prerelease version, got '$version'" }

$files = 'rustyfiles.exe', 'directlook.exe', 'rustyfiles-shellguard.exe', 'rustyfiles-elevated.exe', 'rustyfiles_dialog.dll'
New-Item -ItemType Directory publish | Out-Null
foreach ($file in $files) { Copy-Item "target/release/$file" publish }
Copy-Item LICENSE publish

# As in release.yml, the hook only replaces the execution stub. Keep the launcher outside publish.
$launcher = Resolve-Path target/release/rustyfiles-launcher.exe
$hook = "powershell -NoProfile -ExecutionPolicy Bypass -File $PSScriptRoot/vpk-sign.ps1 $launcher {{file}}"
vpk pack -u BlazzFiles -v $version -r win-x64 -c win -p publish -e rustyfiles.exe --packTitle BlazzFiles --packAuthors 'Özer Güzel' `
    -i crates/rf-app/assets/rustyfiles.ico -s crates/rf-app/assets/splash.gif --splashProgressColor '#ff6a1a' `
    --signParallel 1 --signTemplate $hook
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if (!(Get-Item Releases/BlazzFiles-win-Setup.exe).Length) { throw 'Empty installer' }
$feed = Get-Content Releases/releases.win.json -Raw | ConvertFrom-Json
$full = $feed.Assets | Where-Object { $_.Type -eq 'Full' -and $_.PackageId -eq 'BlazzFiles' -and $_.Version -eq $version }
if (!$full -or (Get-FileHash -LiteralPath "Releases/$($full.FileName)").Hash -ne $full.SHA256) {
    throw "Missing or invalid full update package for BlazzFiles $version"
}

$zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path Releases/BlazzFiles-win-Portable.zip))
try {
    foreach ($file in ($files + 'LICENSE')) {
        if (!$zip.GetEntry("current/$file").Length) { throw "Missing or empty current/$file" }
    }
    # Velopack names the root stub after the package, not the executable in current/.
    $entry = $zip.GetEntry('BlazzFiles.exe')
    if (!$entry) { throw "Missing BlazzFiles.exe; ZIP entries: $($zip.Entries.FullName -join ', ')" }
    $stream = $entry.Open()
    try {
        if ((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash $launcher).Hash) {
            throw 'The portable root BlazzFiles.exe is not our launcher'
        }
    } finally { $stream.Dispose() }
} finally { $zip.Dispose() }

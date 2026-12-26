# Builds a Windows installer. Does not change the running application.
[CmdletBinding()]
param(
    [string]$MakeNsis,
    [string]$OutputFolder,
    [switch]$Offline,
    [switch]$PackageOnly
)
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$machine = 'x86_64-pc-windows-msvc'
$version = (Get-Content -Raw -LiteralPath (Join-Path $project 'music-island.version')).Trim()
if ($version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Expected major.minor.patch' }
if (-not $OutputFolder) { $OutputFolder = Join-Path $project "dist\$version" }
if (-not $MakeNsis) { $MakeNsis = (Get-Command makensis.exe -ErrorAction Stop).Source }
$MakeNsis = (Resolve-Path -LiteralPath $MakeNsis).Path
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $project 'target' }
$program = Join-Path $target "$machine\release\DynamicIsland.exe"
$folder = New-Item -ItemType Directory -Force -Path $OutputFolder
$package = Join-Path $folder.FullName "Dynamic-Island-$version-Setup-x64.exe"
function Assert-IslandVersion([System.IO.FileInfo]$File) {
    $info = $File.VersionInfo
    $fixed = @($info.FileMajorPart,$info.FileMinorPart,$info.FileBuildPart,$info.FilePrivatePart) -join '.'
    if ($info.ProductName -ne 'Dynamic Island' -or $info.ProductVersion -ne $version -or
        $info.FileVersion -ne $version -or $fixed -ne "$version.0") {
        throw "Version mismatch for $($File.Name), expected $version, found $($info.ProductVersion) / $($info.FileVersion) / $fixed"
    }
}
Push-Location -LiteralPath $project
try {
    if (-not $PackageOnly) {
        $arguments = @('build', '--release', '--bin', 'DynamicIsland', '--locked', '--features', 'music-island', '--target', $machine)
        if ($Offline) { $arguments += '--offline' }
        & cargo.exe @arguments
        if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
    }
    $binary = Get-Item -LiteralPath $program
    Assert-IslandVersion $binary
    & "$PSScriptRoot\check-runtime.ps1" -Executable $binary.FullName
    & $MakeNsis '/V2' '/INPUTCHARSET' 'UTF8' '/DMUSIC_ISLAND' "/DAPP_VERSION=$version" "/DPROJECT_DIR=$project" "/DSOURCE_EXE=$($binary.FullName)" "/DOUTPUT_FILE=$package" "$project\installer\setup.nsi"
    if ($LASTEXITCODE -ne 0) { throw "NSIS failed ($LASTEXITCODE)" }
    Assert-IslandVersion (Get-Item -LiteralPath $package)
    Get-FileHash -Algorithm SHA256 -LiteralPath $binary.FullName,$package | Format-List Path, Hash
} finally {
    Pop-Location
}

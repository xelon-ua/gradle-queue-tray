<#
.SYNOPSIS
Downloads gradle-queue-tray, puts it into the programs of the user and starts it.

.PARAMETER Build
Builds the app from this checkout instead of downloading the released one. Needs Rust.

.PARAMETER Uninstall
Stops the app and removes it, with its shortcuts and its settings.

.PARAMETER Startup
Also starts the app after every sign-in.

.PARAMETER Dest
Where the app goes. By default %LOCALAPPDATA%\Programs\gradle-queue-tray.

.PARAMETER NoStart
Does not start the app after installing it.
#>
param(
    [switch]$Build,
    [switch]$Uninstall,
    [switch]$Startup,
    [string]$Dest = (Join-Path $env:LOCALAPPDATA 'Programs\gradle-queue-tray'),
    [switch]$NoStart,
    [string]$Url = 'https://github.com/xelon-ua/gradle-queue-tray/releases/latest/download/gradle-queue-tray.exe'
)

$ErrorActionPreference = 'Stop'
$name = 'gradle-queue-tray'
$exe = Join-Path $Dest "$name.exe"
$menu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$shortcuts = @((Join-Path $menu 'Gradle Queue Tray.lnk'), (Join-Path $menu 'Startup\Gradle Queue Tray.lnk'))

function Stop-Tray {
    Get-Process -Name $name -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $exe } |
        ForEach-Object { Stop-Process -Id $_.Id; $_.WaitForExit(5000) | Out-Null }
}

function New-Shortcut([string]$path) {
    New-Item -ItemType Directory -Force -Path (Split-Path $path) | Out-Null
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($path)
    $shortcut.TargetPath = $exe
    $shortcut.Description = 'The queue of gradle-queue next to the clock'
    $shortcut.Save()
}

if ($Uninstall) {
    Stop-Tray
    $shortcuts | Where-Object { Test-Path $_ } | ForEach-Object { Remove-Item $_ }
    if (Test-Path $exe) { Remove-Item $exe }
    if ((Test-Path $Dest) -and -not (Get-ChildItem -Force $Dest)) { Remove-Item $Dest }
    if (Test-Path 'HKCU:\Software\gradle-queue-tray') { Remove-Item 'HKCU:\Software\gradle-queue-tray' -Recurse }
    Write-Host "$name is removed."
    return
}

if ($Build) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'cargo was not found. Install Rust from https://rustup.rs, or run this without -Build.'
    }
    Push-Location $PSScriptRoot
    try {
        cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo build ended with $LASTEXITCODE" }
    } finally {
        Pop-Location
    }
    $new = Join-Path $PSScriptRoot "target\release\$name.exe"
} else {
    $new = Join-Path ([IO.Path]::GetTempPath()) "$name-$PID.exe"
    Invoke-WebRequest -Uri $Url -OutFile $new -UseBasicParsing
}

Stop-Tray
New-Item -ItemType Directory -Force -Path $Dest | Out-Null
Copy-Item $new $exe -Force
if (-not $Build) { Remove-Item $new }
New-Shortcut $shortcuts[0]
if ($Startup) { New-Shortcut $shortcuts[1] }
if (-not $NoStart) { Start-Process $exe }
Write-Host "$name is in $Dest. Its icon is next to the clock, at first among the hidden icons (the arrow)."

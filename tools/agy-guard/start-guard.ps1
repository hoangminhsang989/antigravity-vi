param(
    [switch]$Build,
    [switch]$InstallPlugin,
    [switch]$WithTray,
    [switch]$InstallStartup,
    [switch]$RemoveStartup
)

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$Exe = Join-Path $Root "target\release\agy-guard.exe"
$StartupLink = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Startup\agy-guard.lnk"

if ($RemoveStartup) {
    if (Test-Path $StartupLink) { Remove-Item $StartupLink -Force; Write-Output "Đã gỡ tự khởi động cùng Windows." }
    exit 0
}

if ($Build -or !(Test-Path $Exe)) {
    if (Get-Command cargo -ErrorAction SilentlyContinue) {
        Write-Output "Đang biên dịch agy-guard (cargo build --release)..."
        Push-Location $Root
        try {
            & cargo build --release
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        } finally {
            Pop-Location
        }
    }
}

if (!(Test-Path $Exe)) {
    Write-Error "Chưa thấy binary: $Exe — cài Rust (https://rustup.rs) rồi chạy 'cargo build --release' trong $Root."
    exit 1
}

if ($InstallPlugin) {
    & $Exe install-plugin
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

if ($InstallStartup) {
    $ws = New-Object -ComObject WScript.Shell
    $sc = $ws.CreateShortcut($StartupLink)
    $sc.TargetPath = "wscript.exe"
    $sc.Arguments = "`"$(Join-Path $Root 'start-guard-hidden.vbs')`""
    $sc.WorkingDirectory = $Root
    $sc.Description = "Antigravity Resource Guard (Daemon + Tray)"
    $sc.Save()
    Write-Output "Đã cài tự khởi động cùng Windows: $StartupLink"
}

$daemonRunning = Get-CimInstance Win32_Process -Filter "Name='agy-guard.exe'" -ErrorAction SilentlyContinue | Where-Object { $_.CommandLine -like "*daemon*" }
if (!$daemonRunning) {
    Start-Process -FilePath $Exe -ArgumentList "daemon" -WorkingDirectory $Root -WindowStyle Hidden
    Start-Sleep -Milliseconds 600
}

& $Exe status

if ($WithTray) {
    $trayRunning = Get-CimInstance Win32_Process -Filter "Name='pythonw.exe'" -ErrorAction SilentlyContinue | Where-Object { $_.CommandLine -like "*tray.pyw*" }
    if (!$trayRunning) {
        $pyw = (Get-Command pythonw.exe -ErrorAction SilentlyContinue).Source
        if ($pyw) {
            Start-Process -FilePath $pyw -ArgumentList "`"$(Join-Path $Root 'tray.pyw')`"" -WorkingDirectory $Root -WindowStyle Hidden
            Write-Output "Đã bật biểu tượng khay hệ thống (System Tray)."
        }
    }
}

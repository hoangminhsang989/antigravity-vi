param(
    [switch]$AutoRestart,
    [switch]$DropFullTranscript,
    [switch]$DryRun,
    [double]$MinMB = 30
)

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$PyArgs = @("$(Join-Path $Root 'compact-sessions.py')", "--min-mb", "$MinMB")
if ($AutoRestart) { $PyArgs += "--auto-restart" }
if ($DropFullTranscript) { $PyArgs += "--drop-full-transcript" }
if ($DryRun) { $PyArgs += "--dry-run" }

& python @PyArgs

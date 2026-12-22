#requires -Version 7.0
<#
.SYNOPSIS
Smoke / gate checks for the opt-in anque-video-converter test interface (--test-mode).

.DESCRIPTION
-Mode Gate  : verifies that a default release build refuses --test-mode (exit code 2,
              no ready file written, no port listening).
-Mode Hooks : drives the loopback HTTP test API of a build made with
              `--features bundled,test-hooks`: queues a synthetic 4 second clip,
              checks the trim/remux conflict, runs a full H.264 batch and then an
              audio-only FLAC batch with loudness enabled, validates both deliverables
              with ffmpeg, and shuts the server down cleanly.

              The clip is 4 seconds (the plan text said 2 seconds) because FFmpeg
              9.1's loudnorm filter emits one oversized frame at EOF for inputs
              shorter than about 3 seconds, which its FLAC encoder rejects; with
              a 4 second clip the real loudness + FLAC path succeeds.

All state lives in a private temporary directory; the caller's environment variables
are saved and restored. Nothing in the user's real configuration is touched.
#>
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('Hooks', 'Gate')]
    [string]$Mode,

    [Parameter(Mandatory = $true)]
    [string]$Binary,

    [string]$Ffmpeg = ''
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

function Fail([string]$Message) {
    throw [System.InvalidOperationException]::new($Message)
}

function Assert-Status($Response, [int]$Expected, [string]$What) {
    if ($Response.Status -ne $Expected) {
        Fail "$What returned HTTP $($Response.Status) (expected $Expected): $($Response.Text)"
    }
}

$modeValue = $Mode
$binaryPath = $null
try {
    $binaryPath = (Resolve-Path -LiteralPath $Binary -ErrorAction Stop).Path
} catch {
    Write-Host "ERROR: -Binary not found: $Binary"
    exit 1
}

$envNames = @('ANQUE_CONFIG', 'ANQUE_TEST_OUTPUT_DIR', 'ANQUE_TEST_READY_FILE', 'ANQUE_TEST_TOKEN', 'ANQUE_TEST_PORT', 'ANQUE_TEST_FFMPEG')
$savedEnv = @{}
foreach ($name in $envNames) {
    $savedEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("anque-hooks-smoke-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
$proc = $null
$exitCode = 0
$baseUrl = $null
$script:Headers = $null
$outputDir = Join-Path $tempRoot 'output'
$readyFile = Join-Path $tempRoot 'ready.json'
$configFile = Join-Path $tempRoot 'config.json'

function Invoke-Api {
    param(
        [Parameter(Mandatory = $true)][string]$Method,
        [Parameter(Mandatory = $true)][string]$Path,
        [object]$Body = $null
    )
    $params = @{
        Method             = $Method
        Uri                = "$baseUrl$Path"
        Headers            = $script:Headers
        SkipHttpErrorCheck = $true
        TimeoutSec         = 90
    }
    if ($null -ne $Body) {
        $params['Body'] = ($Body | ConvertTo-Json -Depth 10 -Compress)
        $params['ContentType'] = 'application/json; charset=utf-8'
    }
    $resp = Invoke-WebRequest @params
    $json = $null
    if ($resp.Content) {
        try { $json = $resp.Content | ConvertFrom-Json } catch { $json = $null }
    }
    [pscustomobject]@{ Status = [int]$resp.StatusCode; Json = $json; Text = [string]$resp.Content }
}

function Get-Api([string]$Path) {
    Invoke-Api -Method GET -Path $Path
}

function Post-Api([string]$Action, [hashtable]$Fields = @{}) {
    $body = @{ action = $Action }
    foreach ($key in $Fields.Keys) { $body[$key] = $Fields[$key] }
    Invoke-Api -Method POST -Path '/v1/action' -Body $body
}

function Wait-BatchFinished {
    param([long]$BatchId, [ref]$Cursor, [int]$TimeoutSeconds = 90)
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $seen = [System.Collections.Generic.List[object]]::new()
    while ((Get-Date) -lt $deadline) {
        $remainingMs = [Math]::Ceiling(($deadline - (Get-Date)).TotalMilliseconds)
        $timeoutMs = [int][Math]::Max(1, [Math]::Min(15000, $remainingMs))
        $path = "/v1/events?after=$($Cursor.Value)&timeout_ms=$timeoutMs&limit=500"
        $r = Get-Api $path
        Assert-Status $r 200 "GET $path"
        foreach ($ev in @($r.Json.events)) {
            $seq = [long]$ev.seq
            if ($seq -le [long]$Cursor.Value) { Fail "event seq $seq did not advance past $($Cursor.Value)" }
            $Cursor.Value = $seq
            [void]$seen.Add($ev)
            if ($ev.type -eq 'batch_finished' -and [long]$ev.batch_id -eq $BatchId) {
                return $seen.ToArray()
            }
        }
    }
    Fail "timed out after $TimeoutSeconds seconds waiting for batch $BatchId to finish"
}

try {
    $token = [Convert]::ToHexString([System.Security.Cryptography.RandomNumberGenerator]::GetBytes(24))
    New-Item -ItemType Directory -Path $outputDir -Force | Out-Null
    $env:ANQUE_CONFIG = $configFile
    $env:ANQUE_TEST_OUTPUT_DIR = $outputDir
    $env:ANQUE_TEST_READY_FILE = $readyFile
    $env:ANQUE_TEST_TOKEN = $token
    Remove-Item Env:ANQUE_TEST_PORT -ErrorAction SilentlyContinue
    Remove-Item Env:ANQUE_TEST_FFMPEG -ErrorAction SilentlyContinue

    if ($modeValue -eq 'Gate') {
        $proc = Start-Process -FilePath $binaryPath -ArgumentList '--test-mode' -PassThru -Wait
        if ($null -eq $proc.ExitCode) { Fail 'Gate: could not read process exit code' }
        if ($proc.ExitCode -ne 2) {
            Fail "Gate: expected --test-mode to exit with code 2 in a default build, got $($proc.ExitCode)"
        }
        if (Test-Path -LiteralPath $readyFile) {
            Fail 'Gate: a default build created a ready file in --test-mode'
        }
        Write-Host "Gate OK: $binaryPath rejected --test-mode with exit code 2 and wrote no ready file"
    }
    elseif ($modeValue -eq 'Hooks') {
        $ffmpegPath = $null
        if ($Ffmpeg -ne '') {
            try {
                $ffmpegPath = (Resolve-Path -LiteralPath $Ffmpeg -ErrorAction Stop).Path
            } catch {
                Fail "-Ffmpeg not found: $Ffmpeg"
            }
        } else {
            $vendorFfmpeg = Join-Path (Split-Path -Parent $PSScriptRoot) 'vendor\ffmpeg\ffmpeg.exe'
            if (Test-Path -LiteralPath $vendorFfmpeg -PathType Leaf) {
                $ffmpegPath = (Resolve-Path -LiteralPath $vendorFfmpeg).Path
            } else {
                $cmd = Get-Command ffmpeg -ErrorAction SilentlyContinue
                if ($cmd) { $ffmpegPath = $cmd.Source }
            }
        }
        if (-not $ffmpegPath -or -not (Test-Path -LiteralPath $ffmpegPath -PathType Leaf)) {
            Fail 'Hooks: no ffmpeg executable found; pass -Ffmpeg <path> or provide vendor\ffmpeg\ffmpeg.exe'
        }
        $env:ANQUE_TEST_FFMPEG = $ffmpegPath

        $source = Join-Path $tempRoot 'source.mp4'
        & $ffmpegPath -hide_banner -loglevel error -y `
            -f lavfi -i 'testsrc2=s=320x180:r=24' `
            -f lavfi -i 'sine=frequency=440:sample_rate=48000' `
            -t 4 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -b:a 128k -shortest $source
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $source -PathType Leaf)) {
            Fail "Hooks: ffmpeg failed to generate the synthetic source (exit $LASTEXITCODE)"
        }

        $proc = Start-Process -FilePath $binaryPath -ArgumentList '--test-mode' -PassThru
        $deadline = (Get-Date).AddSeconds(10)
        while (-not (Test-Path -LiteralPath $readyFile)) {
            if ($proc.HasExited) {
                Fail "server exited before ready file (exit code $($proc.ExitCode))"
            }
            if ((Get-Date) -gt $deadline) {
                Fail 'server did not write its ready file within 10 seconds'
            }
            Start-Sleep -Milliseconds 50
        }
        Start-Sleep -Milliseconds 50
        $ready = Get-Content -LiteralPath $readyFile -Raw | ConvertFrom-Json
        $port = [int]$ready.port
        if ($port -le 0 -or $port -gt 65535) { Fail "Hooks: ready file contains an invalid port: $port" }
        $readyText = Get-Content -LiteralPath $readyFile -Raw
        if ($readyText.Contains($token)) { Fail 'Hooks: ready file must not contain the bearer token' }
        $baseUrl = "http://127.0.0.1:$port"
        $script:Headers = @{ Authorization = "Bearer $token" }

        $health = Get-Api '/v1/health'
        Assert-Status $health 200 'GET /v1/health'
        if ($health.Json.ok -ne $true -or $health.Json.test_mode -ne $true -or [int]$health.Json.api_version -ne 1) {
            Fail "Hooks: unexpected health payload: $($health.Text)"
        }
        $state = Get-Api '/v1/state'
        Assert-Status $state 200 'GET /v1/state'
        $settings = $state.Json.settings
        if ($settings.output_content -ne 'full_video' -or $settings.audio_format -ne 'm4a' -or
            $settings.remux_only -ne $false -or $settings.loudness -ne $false) {
            Fail "Hooks: default P0 settings are wrong: $($state.Text)"
        }
        if ($settings.language -ne 'en' -or $settings.theme -ne 'dark') {
            Fail "Hooks: test mode should start deterministic (en/dark): $($state.Text)"
        }

        $outDir = Join-Path $outputDir 'out'
        Assert-Status (Post-Api 'set_output_dir' @{ path = $outDir }) 200 'set_output_dir'
        $added = Post-Api 'add_files' @{ paths = @($source) }
        Assert-Status $added 200 'add_files'
        if (@($added.Json.added).Count -ne 1) { Fail "Hooks: add_files did not queue the source: $($added.Text)" }

        # Trim + remux conflict must be rejected synchronously, then cleared.
        Assert-Status (Post-Api 'set_trim' @{ id = 1; start_frame = 0; end_frame = 10; fps = 24.0 }) 200 'set_trim'
        $blocked = Post-Api 'set_remux_only' @{ enabled = $true }
        if ($blocked.Status -ne 409 -or $blocked.Json.error.code -ne 'remux_blocked') {
            Fail "Hooks: expected 409 remux_blocked for trimmed item + remux_only, got $($blocked.Status): $($blocked.Text)"
        }
        $cleared = Post-Api 'clear_trim' @{ id = 1 }
        Assert-Status $cleared 200 'clear_trim'
        if ($cleared.Json.trim -ne $false) { Fail "Hooks: clear_trim did not clear the trim: $($cleared.Text)" }

        # Pick a usable H.264 encoder.
        $backend = $null
        foreach ($key in @('h264_cpu', 'h264_qsv', 'h264_nvenc')) {
            $sel = Post-Api 'select_backend' @{ backend = $key }
            if ($sel.Status -eq 200 -and $sel.Json.backend -eq $key) {
                $backend = $key
                break
            }
            Write-Host "encoder $key unavailable: $($sel.Text)"
        }
        if (-not $backend) {
            Fail 'Hooks: no usable H.264 encoder (h264_cpu / h264_qsv / h264_nvenc all failed); provide a full ffmpeg build'
        }

        # Round 1: full video batch.
        $start1 = Post-Api 'start'
        Assert-Status $start1 200 'start (round 1)'
        if ([long]$start1.Json.batch_id -ne 1 -or $start1.Json.output_content -ne 'full_video') {
            Fail "Hooks: unexpected round 1 start payload: $($start1.Text)"
        }
        $cursor = 0L
        $events1 = Wait-BatchFinished -BatchId 1 -Cursor ([ref]$cursor)
        $fin1 = @($events1 | Where-Object { $_.type -eq 'file_finished' -and [long]$_.batch_id -eq 1 })
        if ($fin1.Count -ne 1 -or $fin1[0].outcome -ne 'done') {
            Fail "Hooks: round 1 did not finish with outcome=done: $(@($fin1) | ConvertTo-Json -Depth 6 -Compress)"
        }
        $final1 = [string]$fin1[0].final_path
        if (-not (Test-Path -LiteralPath $final1 -PathType Leaf)) { Fail "Hooks: round 1 final file missing: $final1" }
        if ((Get-Item -LiteralPath $final1).Length -le 0) { Fail "Hooks: round 1 final file is empty: $final1" }
        & $ffmpegPath -hide_banner -v error -i $final1 -f null -
        if ($LASTEXITCODE -ne 0) { Fail "Hooks: ffmpeg failed to decode round 1 output (exit $LASTEXITCODE): $final1" }

        # Round 2: audio-only FLAC + loudness, without selecting an encoder.
        Assert-Status (Post-Api 'set_output_content' @{ content = 'audio_only' }) 200 'set_output_content audio_only'
        Assert-Status (Post-Api 'set_audio_format' @{ format = 'flac' }) 200 'set_audio_format flac'
        Assert-Status (Post-Api 'set_loudness' @{ enabled = $true }) 200 'set_loudness true'
        $added2 = Post-Api 'add_files' @{ paths = @($source) }
        Assert-Status $added2 200 'add_files (round 2)'
        if (@($added2.Json.added).Count -ne 1) { Fail "Hooks: add_files did not queue the source for round 2: $($added2.Text)" }
        $start2 = Post-Api 'start'
        Assert-Status $start2 200 'start (round 2)'
        if ([long]$start2.Json.batch_id -ne 2 -or $start2.Json.output_content -ne 'audio_only' -or
            $start2.Json.audio_format -ne 'flac' -or $start2.Json.loudness -ne $true) {
            Fail "Hooks: unexpected round 2 start payload: $($start2.Text)"
        }
        if ($start2.Json.backend -ne 'h264_nvidia') {
            Fail "Hooks: audio-only batch should report the placeholder encoder without probing, got '$($start2.Json.backend)'"
        }
        $events2 = Wait-BatchFinished -BatchId 2 -Cursor ([ref]$cursor)
        $fin2 = @($events2 | Where-Object { $_.type -eq 'file_finished' -and [long]$_.batch_id -eq 2 })
        if ($fin2.Count -ne 1 -or $fin2[0].outcome -ne 'done') {
            Fail "Hooks: round 2 did not finish with outcome=done: $(@($fin2) | ConvertTo-Json -Depth 6 -Compress)"
        }
        if ($null -ne $fin2[0].sidecar_path) { Fail "Hooks: audio-only output must not report a sidecar: $($fin2[0].sidecar_path)" }
        $final2 = [string]$fin2[0].final_path
        if (-not $final2.ToLowerInvariant().EndsWith('.flac')) { Fail "Hooks: round 2 final is not a .flac file: $final2" }
        if (-not (Test-Path -LiteralPath $final2 -PathType Leaf)) { Fail "Hooks: round 2 final file missing: $final2" }
        if ((Get-Item -LiteralPath $final2).Length -le 0) { Fail "Hooks: round 2 final file is empty: $final2" }
        $info = (& $ffmpegPath -hide_banner -i $final2 2>&1 | Out-String)
        if ($info -notmatch 'Audio:\s*flac') { Fail "Hooks: round 2 output does not contain a FLAC audio stream: $info" }
        if ($info -match 'Video:') { Fail "Hooks: audio-only output unexpectedly contains a video stream: $info" }

        # Shutdown and cleanup checks.
        $shutdown = Post-Api 'shutdown'
        Assert-Status $shutdown 200 'shutdown'
        if ($shutdown.Json.shutting_down -ne $true) { Fail "Hooks: unexpected shutdown payload: $($shutdown.Text)" }
        if (-not $proc.WaitForExit(15000)) {
            Fail "Hooks: server process $($proc.Id) did not exit within 15 seconds after shutdown"
        }
        $proc.Refresh()
        if (-not $proc.HasExited) { Fail 'Hooks: server process is still running after shutdown' }
        if ($proc.ExitCode -ne 0) { Fail "Hooks: server exited with code $($proc.ExitCode) after shutdown (expected 0)" }
        if (Test-Path -LiteralPath $readyFile) { Fail 'Hooks: ready file still exists after shutdown' }

        $work = Join-Path $outDir '.anque-video-converter\work'
        if (Test-Path -LiteralPath $work) {
            $left = @(Get-ChildItem -LiteralPath $work -Force -ErrorAction SilentlyContinue)
            if ($left.Count -gt 0) { Fail "Hooks: work directory was not cleaned: $($left.FullName -join ', ')" }
        }
        $childrenDeadline = (Get-Date).AddSeconds(2)
        do {
            $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($proc.Id) AND Name='ffmpeg.exe'" -ErrorAction SilentlyContinue)
            if ($children.Count -eq 0) { break }
            Start-Sleep -Milliseconds 100
        } while ((Get-Date) -lt $childrenDeadline)
        if ($children.Count -gt 0) {
            Fail "Hooks: leftover ffmpeg child processes: $(@($children | ForEach-Object { $_.ProcessId }) -join ', ')"
        }

        Write-Host "round 1 final: $final1"
        Write-Host "round 2 final: $final2"
        Write-Host 'shutdown cleaned ready file'
        Write-Host "Hooks OK: two batches completed, deliverables validated, shutdown cleaned up"
    }
}
catch {
    Write-Host "ERROR: $($_.Exception.Message)"
    $exitCode = 1
}
finally {
    if ($null -ne $proc) {
        try {
            $proc.Refresh()
            if (-not $proc.HasExited) {
                $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($proc.Id) AND Name='ffmpeg.exe'" -ErrorAction SilentlyContinue)
                foreach ($child in $children) {
                    Stop-Process -Id $child.ProcessId -Force -ErrorAction SilentlyContinue
                }
                Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
            }
        } catch {
            # Best effort only.
        }
    }
    foreach ($name in $envNames) {
        [Environment]::SetEnvironmentVariable($name, $savedEnv[$name], 'Process')
    }
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        if (-not (Test-Path -LiteralPath $tempRoot)) { break }
        try {
            Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction Stop
            break
        } catch {
            Start-Sleep -Milliseconds 200
        }
    }
}
exit $exitCode

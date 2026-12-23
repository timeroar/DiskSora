# Run only the debug UI with isolated settings and generated fixtures.
param([string]$Executable="target\debug\disksora-desktop.exe", [switch]$MenuInput)
$ErrorActionPreference = "Stop"
$work = Join-Path $PSScriptRoot ("..\target\gpui-qa\" + [guid]::NewGuid().ToString("N"))
[void][IO.Directory]::CreateDirectory($work)
$client = Join-Path $work "disksora-desktop.exe"
Copy-Item -LiteralPath $Executable -Destination $client
$cases = @("", "--demo=duplicates", "--demo=similar", "--demo=overview", "--tool=overview", "--demo=confirm",
    "--demo=disk --ui-sunburst --ui-zoom=b --ui-export", "--demo=disk --ui-ctx",
    "--demo=duplicates --ui-ctx", "--ui-help", "--ui-settings", "--ui-settings --prefs=advanced", "--ui-settings --prefs=cache", "--ui-settings --prefs=presets", "--ui-filters",
    "--ui-settings --prefs=presets --ui-preset-new", "--ui-software-demo=many", "--ui-software-demo=single", "--ui-software-demo=progress", "--ui-software-demo=result", "--ui-software-demo=queue", "--ui-software-demo=log", "--ui-software-demo=details")
foreach ($tab in "apps","system","hidden","store","packages","recent","updates","startup","leftovers","trace","associate","quarantine"){
    $cases += "--ui-software-demo=$tab"
}
$cases += "--ui-settings --prefs=presets --ui-preset-new --ui-preset-tools"
$cases += "--ui-software-demo=loading", "--ui-software-demo=refreshing", "--ui-software-demo=switching --ui-dark"
$cases += "--ui-software-demo=update-check", "--ui-software-demo=update-confirm", "--ui-software-demo=update-progress", "--ui-software-demo=update-queue --ui-dark", "--ui-software-demo=update-log"
$cases += "--ui-software-demo=restore", "--ui-software-demo=restore-review --ui-dark", "--tool=video_optimizer --ui-no-ffmpeg", "--tool=similar_videos --ui-external"
foreach ($tool in "duplicates","similar_images","similar_videos","same_music","disk_usage","big_files","empty_files","empty_folders","temporary","broken_files","bad_extensions","bad_names","invalid_symlinks","exif_remover","video_optimizer"){
    $cases += "--tool=$tool --ui-opts"
}
$failed = @()
foreach ($case in $cases) {
    $id = [array]::IndexOf($cases,$case)
    $stderr = Join-Path $work "$id.log"
    $process = Start-Process -FilePath $client -WindowStyle Hidden -PassThru -RedirectStandardError $stderr -ArgumentList "--portable --auto-quit-ms=1150 --ui-size=880x630 $case"
    if (!$process.WaitForExit(25000)) { throw "Timed out $case" }
    if ($process.ExitCode -ne 0 -or (Select-String -Path $stderr -Pattern 'panicked')){
        $failed += $case
        Get-Content -LiteralPath $stderr -Tail 8
    } else { Write-Output "OK  $case" }
}
if ($failed.Count) {throw "Failed $($failed -join ', ')"}
foreach ($ext in 'json','csv','txt'){
    if (!(Get-ChildItem -Path (Join-Path $work "config\exports\*.$ext") -File | Where-Object Length -gt 0)){throw "Missing $ext export"}
}
if ($MenuInput) {
    $sample = Join-Path $work "broken-fixture"
    $slow = Join-Path $work "slow-fixture"
    [void][IO.Directory]::CreateDirectory($sample)
    [void][IO.Directory]::CreateDirectory($slow)
    [IO.File]::WriteAllText((Join-Path $sample "invalid.json"), ("{oops!" * 2000))
    [IO.File]::WriteAllText((Join-Path $sample "invalid.png"), ("invalid" * 2000))
    [IO.File]::WriteAllText((Join-Path $sample "valid.json"), (" " * 4096) + "{}")
    $writer = [IO.File]::CreateText((Join-Path $slow "large.xml"))
    try {
        $writer.Write("<root>")
        $chunk = "<i/>" * 65536
        for ($n=0; $n -lt 960; $n++) { $writer.Write($chunk) }
        $writer.Write("</root>")
    } finally { $writer.Dispose() }
    $stopLog=Join-Path $work "stop-input.log"
    & $client --portable --tool=broken_files --ui-size=990x650 --auto-quit-ms=3200 --auto-scan "--include=$slow" --ui-stop-test 2>$stopLog
    if ($LASTEXITCODE -ne 0 -or !(Select-String -Path $stopLog -Pattern "stop button verified") -or !(Select-String -Path $stopLog -Pattern "partial results verified")) {
        Get-Content -LiteralPath $stopLog -Tail 12
        throw "Stop button did not cancel broken file scan"
    }
    $stopLog=Join-Path $work "stop-paused.log"
    & $client --portable "--test-broken-stop=$slow" 2>$stopLog
    if ($LASTEXITCODE -ne 0 -or !(Select-String -Path $stopLog -Pattern "broken stop verified")) {throw "Paused scan did not stop"}
    Remove-Item -LiteralPath (Join-Path $slow "large.xml")
    # The parent and detector must agree on the same portable configuration.
    $cfg = Join-Path $work "config"
    $cache = Join-Path $work "cache moved"
    [void][IO.Directory]::CreateDirectory($cfg)
    $settings = @{
        language="zh-CN";dark_theme=$false;ui_scale=1;play_sound_on_complete=$false
        notify_on_complete=$false;hide_hard_links=$true;default_to_trash=$true
        thread_number=0;recent_paths=@();recent_scan_times=@();presets=@()
        accent_index=2;cache_override=$cache
    } | ConvertTo-Json
    [IO.File]::WriteAllText((Join-Path $cfg "settings.json"), $settings, [Text.UTF8Encoding]::new($false))
    $resultLog=Join-Path $work "broken-results.log"
    foreach ($run in 1,2) {
        & $client --portable --ui-size=990x650 --auto-quit-ms=2250 --tool=broken_files "--include=$sample" --auto-scan --ui-ctx --ui-result-test 2>$resultLog
        if ($LASTEXITCODE -ne 0 -or !(Select-String -Path $resultLog -Pattern "broken results verified")) {
            Get-Content -LiteralPath $resultLog -Tail 12
            throw "Broken file results failed"
        }
    }
    if (!(Get-ChildItem -Path (Join-Path $cache "cache_broken_files_*.bin") -File | Where-Object Length -gt 0)) {
        throw "Custom cache did not receive detector output"
    }
    Write-Output "OK  broken files, stop button, paused stop, custom cache and two result passes"

    # Hit-testing needs a visible GPUI render pass. The fixture dispatches only
    # window-local input and never moves the system mouse pointer.
    foreach ($test in @(
        @{Args=@("--ui-settings","--prefs=presets","--ui-preset-test"); Expect="preset create edit reload verified"},
        @{Args=@("--ui-software-demo=update-click"); Expect="update modal verified"},
        @{Args=@("--ui-software-demo=update-stop"); Expect="update queue stop verified"},
        @{Args=@("--ui-software-demo=stop-batch"); Expect="uninstall queue stop verified"},
        @{Args=@("--ui-software-demo=restore-test"); Expect="selected restore verified"},
        @{Args=@("--ui-software-demo=updates","--ui-message-test"); Expect="source messages verified"},
        @{Args=@("--tool=similar_videos","--ui-ffmpeg-test"); Expect="ffmpeg setup verified"},
        @{Args=@("--ui-software-demo=cancel"); Expect="uninstall modal cancel verified"}
    )) {
        $log = Join-Path $work "dialog-input.log"
        $flags = $test.Args
        & $client --portable --auto-quit-ms=1800 --ui-size=990x650 @flags 2>$log
        if ($LASTEXITCODE -ne 0 -or !(Select-String -Path $log -Pattern $test.Expect)) {
            Get-Content -LiteralPath $log -Tail 12
            throw "Dialog test failed $flags"
        }
        Write-Output "OK  $($test.Expect)"
    }
    $optionsLog = Join-Path $work "options-input.log"
    & $client --portable --auto-quit-ms=3000 --ui-size=880x630 --demo=disk --ui-ctx --ui-options-test 2>$optionsLog
    if ($LASTEXITCODE -ne 0 -or !(Select-String -Path $optionsLog -Pattern "disk options verified")) {
        Get-Content -LiteralPath $optionsLog -Tail 12
        throw "Disk options input failed"
    }
    Write-Output "OK  disk options, chart values and type filter"
    $spaceLog = Join-Path $work "shared-input.log"
    & $client --portable --auto-quit-ms=3000 --ui-size=1014x754 --demo=temporary --ui-ctx --ui-space-test 2>$spaceLog
    if ($LASTEXITCODE -ne 0 -or !(Select-String -Path $spaceLog -Pattern "shared tabs verified")) {
        Get-Content -LiteralPath $spaceLog -Tail 12
        throw "Shared scan tab switch failed"
    }
    Write-Output "OK  temporary scan, large files tab and unchanged filters"
    $treeLog = Join-Path $work "tree-resize.log"
    & $client --portable --auto-quit-ms=3500 --ui-size=1300x800 --demo=disk --ui-ctx --ui-tree-test 2>$treeLog
    if ($LASTEXITCODE -ne 0 -or !(Select-String -Path $treeLog -Pattern "tree resize and reset verified")) {
        Get-Content -LiteralPath $treeLog -Tail 12
        throw "Directory tree resize failed"
    }
    foreach ($demo in "disk","duplicates") {
        $stderr = Join-Path $work "$demo-input.log"
        # Keep the file and folder in view even on narrow windows.
        $zoom = @()
        if ($demo -eq "disk") { $zoom = @("--ui-zoom=b") }
        & $client --portable --auto-quit-ms=3500 --ui-size=1050x735 "--demo=$demo" --ui-ctx --ui-menu-test @zoom 2>$stderr
        if ($demo -eq "disk" -and !(Select-String -Path $stderr -Pattern "tree selection verified")) {
            Get-Content -LiteralPath $stderr -Tail 12
            throw "Tree selection test failed"
        }
        if ($LASTEXITCODE -ne 0 -or !(Select-String -Path $stderr -Pattern "menu input verified")) {
            Get-Content -LiteralPath $stderr -Tail 12
            throw "Menu input failed for $demo"
        }
        Write-Output "OK  $demo right click and follow-up"
    }
}
Remove-Item -LiteralPath $client
Write-Output "Passed $($cases.Count) launch scenarios and three export checks"

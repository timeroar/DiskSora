# Build both Windows x64 packages from the same verified executable.
param([string]$Toolchain = "1.100.1-msvc", [string]$Tag, [switch]$TestSetup)
$ErrorActionPreference = "Stop"
Push-Location (Join-Path $PSScriptRoot "..")
try {
    $metadata = cargo "+$Toolchain" metadata --format-version 1 --locked --no-deps | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed" }
    $version = ($metadata.packages | Where-Object name -eq "disksora-desktop").version
    if (!$version) { throw "Missing desktop package" }
    if ($Tag -and $Tag -cne "v$version") { throw "Tag must match v$version" }
    $nsis = Get-Command makensis.exe -ErrorAction SilentlyContinue
    $compiler = if ($nsis) {
        $nsis.Source
    } else {
        $nsisDir = Get-Item "HKLM:\SOFTWARE\WOW6432Node\NSIS" -ErrorAction SilentlyContinue
        if (!$nsisDir) { throw "Install NSIS 3 or add makensis.exe to PATH" }
        Join-Path ($nsisDir.GetValue("")) "makensis.exe"
    }
    if (!(Test-Path -LiteralPath $compiler)) { throw "NSIS 3 is required" }
    $sdk = (Get-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\Microsoft\Microsoft SDKs\Windows\v10.0").InstallationFolder
    $mt = Get-ChildItem "$sdk\bin\*\x64\mt.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
    if (!$mt) { throw "Windows SDK mt.exe is required" }
    $hostTarget = rustc "+$Toolchain" -vV | Select-String "^host: x86_64-pc-windows-msvc$"
    if (!$hostTarget) { throw "Select an x86_64-pc-windows-msvc toolchain" }
    cargo "+$Toolchain" build --locked --release -p disksora-desktop
    if ($LASTEXITCODE -ne 0) { throw "Desktop build failed" }
    $exe = Join-Path $metadata.target_directory "release\disksora-desktop.exe"
    $out = Join-Path $PWD "dist\disksora-$version"
    $stage = Join-Path $metadata.target_directory ("package-desktop\" + [guid]::NewGuid().ToString("N"))
    [void][IO.Directory]::CreateDirectory($stage)
    [void][IO.Directory]::CreateDirectory($out)
    $client = Join-Path $stage "DiskSora.exe"
    Copy-Item -LiteralPath $exe -Destination $client
    # Keep GPUI common controls and PerMonitorV2 settings. Apply the requested
    # execution level to the distribution copy only, before signing.
    $manifest = Join-Path $stage "application.manifest"
    & $mt.FullName -nologo "-inputresource:$client;#1" "-out:$manifest"
    if ($LASTEXITCODE -ne 0) { throw "Failed to read embedded manifest" }
    $xml = [xml][IO.File]::ReadAllText($manifest)
    $policy = [xml][IO.File]::ReadAllText((Resolve-Path "crates/disksora-desktop/winres/disksora.manifest"))
    $requested = "//*[local-name()='requestedExecutionLevel']"
    $level = $policy.SelectSingleNode($requested).GetAttribute("level")
    if ($level -ne "requireAdministrator") { throw "Unexpected execution level" }
    $xml.SelectSingleNode($requested).SetAttribute("level", $level)
    $xml.Save($manifest)
    & $mt.FullName -nologo -manifest $manifest "-outputresource:$client;#1"
    if ($LASTEXITCODE -ne 0) { throw "Failed to apply manifest" }
    $verified = Join-Path $stage "verified.manifest"
    & $mt.FullName -nologo "-inputresource:$client;#1" "-out:$verified"
    if ($LASTEXITCODE -ne 0) { throw "Failed to verify embedded manifest" }
    $actual = [xml][IO.File]::ReadAllText($verified)
    if ($actual.SelectSingleNode($requested).GetAttribute("level") -ne $level -or
        $actual.SelectSingleNode("//*[local-name()='dpiAwareness']").InnerText -notmatch "PerMonitorV2") {
        throw "Unexpected execution level or DPI settings"
    }
    $payload = Join-Path $stage "payload"
    [void][IO.Directory]::CreateDirectory($payload)
    Move-Item -LiteralPath $client -Destination $payload
    if (Test-Path -LiteralPath "LICENSE") {
        Copy-Item -LiteralPath "LICENSE" -Destination $payload
    } else {
        $license = ($metadata.packages | Where-Object name -eq "disksora-desktop").license
        [IO.File]::WriteAllText("$payload\LICENSE", "DiskSora $version - $license", [Text.UTF8Encoding]::new($false))
    }
    Copy-Item -LiteralPath "NOTICE" -Destination $payload
    Copy-Item -LiteralPath "packaging/windows/README.txt" -Destination $payload
    $licenses = Join-Path $payload "licenses"
    Copy-Item -LiteralPath "licenses" -Destination $licenses -Recurse
    Copy-Item -LiteralPath "crates/disksora-uninstall/NOTICE" -Destination "$licenses\RID-Uninstaller.txt"
    Copy-Item -LiteralPath "third_party/czkawka_core/LICENSE_MIT" -Destination "$licenses\czkawka_core.txt"

    python "$PSScriptRoot/windows-notices.py" --toolchain $Toolchain --output $licenses
    if ($LASTEXITCODE -ne 0) { throw "Third-party notice or source verification failed" }

    $zip = Join-Path $out "DiskSora-$version-windows-x64-portable.zip"
    $setup = Join-Path $out "DiskSora-$version-x64-setup.exe"
    & "$PSScriptRoot/../packaging/windows/build-setup.ps1" -Compiler $compiler -Payload $payload -Setup $setup -Version $version
    if ($TestSetup) {
        $qa = Join-Path $stage "setup-tests"
        [void][IO.Directory]::CreateDirectory($qa)
        $testExe = Join-Path $qa "SetupTests.exe"
        & "$PSScriptRoot/../packaging/windows/build-setup.ps1" -Compiler $compiler -Payload $payload -Setup $testExe -Version $version -TestMode
        foreach ($language in 'zh-CN','en-US') {
            $dir = Join-Path $qa $language
            [void][IO.Directory]::CreateDirectory($dir)
            Copy-Item -LiteralPath $testExe -Destination $dir
            $test = Start-Process -FilePath "$dir\SetupTests.exe" -ArgumentList $language -WindowStyle Hidden -PassThru -Wait
            if ($test.ExitCode -ne 0) { throw "Setup test failed. See $dir\failure.log" }
            Write-Output "Setup tests passed for $language. Screenshots in $dir"
        }
    }
    # Only the ZIP receives the marker. Installed builds keep per-user settings.
    [IO.File]::WriteAllText("$payload\DiskSora.portable", "DiskSora $version", [Text.UTF8Encoding]::new($false))
    Compress-Archive -Path "$payload\*" -DestinationPath $zip -Force
    $files = foreach ($file in $zip,$setup) {
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        [ordered]@{ name = [IO.Path]::GetFileName($file); sha256 = $hash }
    }
    $manifest = [ordered]@{ version = $version; files = @($files) } | ConvertTo-Json -Depth 3
    [IO.File]::WriteAllText((Join-Path $out "latest.json"), $manifest, [Text.UTF8Encoding]::new($false))
    $sums = foreach ($entry in $files) { "$($entry.sha256)  $($entry.name)" }
    [IO.File]::WriteAllLines((Join-Path $out "SHA256SUMS"), [string[]]$sums, [Text.UTF8Encoding]::new($false))
    Write-Output $zip,$setup
} finally {
    Pop-Location
}

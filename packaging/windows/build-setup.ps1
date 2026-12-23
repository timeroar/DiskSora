param(
    [Parameter(Mandatory)][string]$Compiler,
    [Parameter(Mandatory)][string]$Payload,
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Version,
    [switch]$TestMode
)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+(-[a-zA-Z0-9.-]+)?$') { throw "Invalid version" }
$stage = if ($TestMode) { Split-Path -Parent $Setup } else { Split-Path -Parent $Payload }
$engine = Join-Path $stage 'install-engine.exe'
$build = Join-Path $stage 'Build.cs'
$net = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$desktop = Join-Path $PSScriptRoot '..\..\crates\disksora-desktop\winres'
$numeric = $Version.Split('-')[0]
$flags = @()
$ui = @("/win32manifest:$desktop\disksora.manifest")
if ($TestMode) {
    $flags = @('/DSETUP_TEST')
    $ui = @('/define:SETUP_TEST', '/main:SetupTests', "$PSScriptRoot\SetupTests.cs")
}
& $Compiler /V2 /INPUTCHARSET UTF8 @flags "/DAPP_VERSION=$Version" "/DAPP_VERSION_NUMERIC=$numeric" "/DPAYLOAD=$Payload" "/DSETUP_PATH=$engine" "$PSScriptRoot\disksora.nsi"
if ($LASTEXITCODE) { throw "NSIS engine build failed" }

$hash = (Get-FileHash -LiteralPath "$Payload\DiskSora.exe" -Algorithm SHA256).Hash.ToUpperInvariant()
$bytes = (Get-ChildItem $Payload -File -Recurse | Measure-Object Length -Sum).Sum + 1MB
$source = @"
using System.Reflection;
[assembly: AssemblyTitle("DiskSora Setup")]
[assembly: AssemblyCompany("timeroar")]
[assembly: AssemblyProduct("DiskSora")]
[assembly: AssemblyCopyright("Copyright (c) 2026 timeroar")]
[assembly: AssemblyVersion("$numeric.0")]
[assembly: AssemblyFileVersion("$numeric.0")]
[assembly: AssemblyInformationalVersion("$Version")]
internal static class Build {
    internal const string Version = "$Version";
    internal const long Bytes = $bytes;
    internal const string Hash = "$hash";
}
"@
[IO.File]::WriteAllText($build, $source, [Text.UTF8Encoding]::new($false))

$references = @('WPF\PresentationCore', 'WPF\WindowsBase', 'WPF\PresentationFramework', 'System.Xaml', 'System.Windows.Forms') |
    ForEach-Object { "/reference:$net\$_.dll" }
$argsForCsc = @(
    '/nologo', '/target:winexe', '/platform:x64', '/optimize+', '/codepage:65001',
    "/out:$Setup", "/win32icon:$desktop\disksora.ico",
    "/resource:$PSScriptRoot\wordmark.png,wordmark",
    "/resource:$engine,engine", "/resource:$Payload\LICENSE,license",
    "/resource:$PSScriptRoot\Setup.xaml,layout", "/resource:$PSScriptRoot\lake.jpg,lake",
    "$PSScriptRoot\Setup.cs", "$PSScriptRoot\Engine.cs", $build
)
& "$net\csc.exe" @references @argsForCsc @ui
if ($LASTEXITCODE) { throw "Setup UI build failed" }

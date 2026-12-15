# Run only on a disposable runner: never replace a developer's installed Lattice.
param([Parameter(Mandatory)][string]$Installer, [Parameter(Mandatory)][string]$Artifacts)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Installation checks require a disposable Windows Actions runner.'
}
$existing = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
    Where-Object DisplayName -EQ 'Lattice'
if ($existing -or (Get-Process research-writer -ErrorAction SilentlyContinue)) { throw 'Lattice already exists on this runner.' }
$installRoot = Join-Path $env:RUNNER_TEMP ('lattice-installed-' + [guid]::NewGuid().ToString('N'))
$version = (Get-Content 'src-tauri/tauri.conf.json' -Raw | ConvertFrom-Json).version
$runtimePin = Get-Content 'scripts/synara-runtime.json' -Raw | ConvertFrom-Json
$nodeVersion = $runtimePin.nodeVersion
New-Item -ItemType Directory -Force -Path $Artifacts | Out-Null
$installed = $false
$texRegPath = 'HKCU:\Software\Classes\.tex'
$texOpenWithPath = 'HKCU:\Software\Classes\.tex\OpenWithProgids'
$seededTexDefault = $false
$prevTexDefault = (Get-ItemProperty -LiteralPath $texRegPath -ErrorAction SilentlyContinue).'(default)'
if ([string]::IsNullOrEmpty($prevTexDefault)) {
    New-Item -Path $texRegPath -Force | Out-Null
    Set-ItemProperty -LiteralPath $texRegPath -Name '(default)' -Value 'LatticeTestPrevTex'
    $prevTexDefault = 'LatticeTestPrevTex'
    $seededTexDefault = $true
}
try {
    $process = Start-Process -FilePath (Resolve-Path $Installer).Path -ArgumentList @('/S', "/D=$installRoot") -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Installer exited with $($process.ExitCode)" }
    $installed = $true
    $installedTexDefault = (Get-ItemProperty -LiteralPath $texRegPath -ErrorAction SilentlyContinue).'(default)'
    if ($installedTexDefault -ne 'Lattice.tex') { throw "Expected HKCU:\Software\Classes\.tex default to be Lattice.tex, got '$installedTexDefault'." }
    $openWithProps = Get-ItemProperty -LiteralPath $texOpenWithPath -ErrorAction SilentlyContinue
    if (-not ($openWithProps -and ($openWithProps.PSObject.Properties.Name -contains 'Lattice.tex'))) {
        throw 'Installer did not register Lattice.tex under HKCU:\Software\Classes\.tex\OpenWithProgids.'
    }
    # Reinstall over the existing installation (upgrade path): the saved backup
    # must stay the pre-Lattice value rather than being overwritten with Lattice.tex.
    $reinstall = Start-Process -FilePath (Resolve-Path $Installer).Path -ArgumentList @('/S', "/D=$installRoot") -WindowStyle Hidden -Wait -PassThru
    if ($reinstall.ExitCode -ne 0) { throw "Reinstall exited with $($reinstall.ExitCode)" }
    $reinstalledBackup = (Get-ItemProperty -LiteralPath $texRegPath -ErrorAction SilentlyContinue).'Lattice.tex_backup'
    if ($reinstalledBackup -ne $prevTexDefault) {
        throw "Reinstall overwrote Lattice.tex_backup (expected '$prevTexDefault', got '$reinstalledBackup')."
    }
    $app = Join-Path $installRoot 'research-writer.exe'
    if ((Get-Item $app).VersionInfo.ProductVersion -ne $version) { throw 'Installed version does not match source.' }
    foreach ($relative in @('synara-runtime/bin/node.exe', 'synara-runtime/licenses/Node-LICENSE.txt',
        'synara-runtime/manifest.json', 'synara-runtime/server/dist/index.mjs', 'synara-runtime/server/dist/client/index.html',
        'presentation-runtime/server.mjs', 'presentation-runtime/manifest.json')) {
        if (-not (Test-Path -LiteralPath (Join-Path $installRoot $relative) -PathType Leaf)) { throw "Missing installed resource: $relative" }
    }
    $manifest = Get-Content (Join-Path $installRoot 'synara-runtime/manifest.json') -Raw | ConvertFrom-Json
    if ($manifest.nodeVersion -ne $nodeVersion) { throw 'Unexpected runtime Node version.' }
    if ($manifest.synaraRevision -ne $runtimePin.revision) { throw 'The bundled Synara is not the pinned revision.' }
    # The Agent SDK ships a 200+ MB claude.exe nothing runs; the build swaps it for a small launcher.
    $claude = @(Get-ChildItem -LiteralPath (Join-Path $installRoot 'synara-runtime/server/node_modules/@anthropic-ai') -Recurse -Filter 'claude.exe' -File -ErrorAction SilentlyContinue)
    if ($claude.Count -lt 1) { throw 'The Claude launcher is missing from the installed Agent.' }
    foreach ($file in $claude) { if ($file.Length -gt 512KB) { throw "Installed $($file.FullName) is $($file.Length) bytes: the SDK's own Claude executable was not replaced." } }
    $installedBytes = (Get-ChildItem -LiteralPath $installRoot -Recurse -File | Measure-Object -Property Length -Sum).Sum
    Write-Host "Installed size: $([math]::Round($installedBytes / 1MB, 1)) MB"
    $bundledNode = Join-Path $installRoot 'synara-runtime/bin/node.exe'
    if ((& $bundledNode --version) -ne "v$nodeVersion") { throw 'Installed Node version does not match the pin.' }
    if ($LASTEXITCODE -ne 0) { throw 'Installed Node did not execute.' }
    # node-pty's ConPTY files must load under the installed Node and run a real pseudo-terminal.
    $ptyProbe = Join-Path $env:RUNNER_TEMP 'pty-probe.mjs'
    Set-Content -LiteralPath $ptyProbe -Encoding utf8 -Value @'
import { createRequire } from "node:module";
const pty = createRequire(process.argv[2] + "/")("node-pty");
const shell = pty.spawn(process.env.ComSpec, ["/d", "/c", "echo lattice-pty-ok"], { cols: 80, rows: 24 });
let output = "";
shell.onData((chunk) => { output += chunk; });
shell.onExit(() => { console.log(output.includes("lattice-pty-ok") ? "pty ok" : "pty output: " + output); process.exit(output.includes("lattice-pty-ok") ? 0 : 1); });
setTimeout(() => { console.log("pty timed out"); process.exit(2); }, 20000);
'@
    & $bundledNode $ptyProbe (Join-Path $installRoot 'synara-runtime/server')
    if ($LASTEXITCODE -ne 0) { throw 'The installed node-pty could not run a ConPTY command.' }
    # The launcher must hand its arguments and exit status to the user's own claude, found the way the
    # adapter finds it: on PATH, where npm installs a claude.cmd.
    $fakeClaude = Join-Path $env:RUNNER_TEMP ('fake-claude-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $fakeClaude | Out-Null
    Set-Content -LiteralPath (Join-Path $fakeClaude 'claude.cmd') -Value "@echo off`r`necho fake-claude %*`r`nexit /b 3" -Encoding ascii
    $savedPath = $env:PATH
    try {
        $env:PATH = "$fakeClaude;$savedPath"
        $launched = & $claude[0].FullName --version 'two words' 2>&1
        if ($LASTEXITCODE -ne 3) { throw "The Claude launcher exited with $LASTEXITCODE, not the 3 its claude returned." }
        if (($launched -join ' ') -notmatch 'fake-claude --version "two words"') { throw "The Claude launcher passed the wrong arguments: $launched" }
    } finally { $env:PATH = $savedPath; Remove-Item -LiteralPath $fakeClaude -Recurse -Force -ErrorAction SilentlyContinue }
    node scripts/check-font-leaks.mjs windows $installRoot
    if ($LASTEXITCODE -ne 0) { throw 'Installed fonts check failed.' }
    # The existing module graph check runs with the installed Node, not the CI Node.
    node --input-type=module -e 'import {checkPresentationRuntime} from "./scripts/check-presentation-runtime.mjs"; await checkPresentationRuntime(process.argv[1], process.argv[2]);' (Join-Path $installRoot 'presentation-runtime') $bundledNode
    if ($LASTEXITCODE -ne 0) { throw 'Installed Open Slide module graph failed.' }
    node scripts/windows-installed-e2e.mjs --app $app --artifacts $Artifacts
    if ($LASTEXITCODE -ne 0) { throw 'Installed app checks failed.' }
} finally {
    foreach ($base in @($env:LOCALAPPDATA, $env:APPDATA)) {
        # The app's log keeps only the error lines of a failed Agent start, not the stack beneath them; the service's own stderr has it.
        $sidecarLogs = Join-Path $base 'app.leo1oel.researchwriter/synara/lattice-logs'
        if (Test-Path -LiteralPath $sidecarLogs) {
            Get-ChildItem -LiteralPath $sidecarLogs -File -Filter 'sidecar*.log' |
                Copy-Item -Destination $Artifacts -Force -ErrorAction SilentlyContinue
        }
        $logs = Join-Path $base 'app.leo1oel.researchwriter/logs'
        if (Test-Path -LiteralPath $logs) {
            Get-ChildItem -LiteralPath $logs -File -Filter '*.log' -Recurse |
                Copy-Item -Destination $Artifacts -Force -ErrorAction SilentlyContinue
        }
    }
    if ($installed) {
        $uninstaller = Join-Path $installRoot 'uninstall.exe'
        if (-not (Test-Path -LiteralPath $uninstaller)) { throw 'Uninstaller is missing.' }
        $process = Start-Process -FilePath $uninstaller -ArgumentList '/S' -WindowStyle Hidden -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw "Uninstaller exited with $($process.ExitCode)" }
        $deadline = (Get-Date).AddSeconds(60)
        while ((Test-Path -LiteralPath (Join-Path $installRoot 'research-writer.exe')) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 250 }
        if (Test-Path -LiteralPath (Join-Path $installRoot 'research-writer.exe')) { throw 'Uninstall left the executable behind.' }
        $registration = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue | Where-Object DisplayName -EQ 'Lattice'
        if ($registration) { throw 'Uninstall left its application registration behind.' }
        $restoredTexDefault = (Get-ItemProperty -LiteralPath $texRegPath -ErrorAction SilentlyContinue).'(default)'
        if ($restoredTexDefault -ne $prevTexDefault) {
            throw "Uninstall did not restore HKCU:\Software\Classes\.tex default (expected '$prevTexDefault', got '$restoredTexDefault')."
        }
        $remainingOpenWith = Get-ItemProperty -LiteralPath $texOpenWithPath -ErrorAction SilentlyContinue
        if ($remainingOpenWith -and ($remainingOpenWith.PSObject.Properties.Name -contains 'Lattice.tex')) {
            throw 'Uninstall left Lattice.tex in HKCU:\Software\Classes\.tex\OpenWithProgids.'
        }
    }
    if ($seededTexDefault) {
        Remove-ItemProperty -LiteralPath $texRegPath -Name '(default)' -ErrorAction SilentlyContinue
    }
}
'Installation, installed resources, native app checks and uninstall passed.' | Set-Content (Join-Path $Artifacts 'install-result.txt')

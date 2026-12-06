#Requires -Version 7
<#
Compiles the per-user Inno Setup installer (.exe) from an assembled Windows
package attempt created by tools/portable/windows-package.ps1.

Requires Inno Setup 6 (ISCC.exe) already present on the machine; never installs
or modifies system tooling.
#>
param(
  [Parameter(Mandatory)][string]$AttemptDir,
  [string]$Release = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ($PSVersionTable.PSVersion.Major -lt 7 -or -not $IsWindows) {
  throw 'Native Windows PowerShell 7 required'
}

$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$resolvedAttempt = (Resolve-Path -LiteralPath $AttemptDir).Path
$script = Join-Path $PSScriptRoot 'windows-installer.mjs'

$nodeArgs = @($script, $repo, $resolvedAttempt)
if ($Release) {
  if ($Release -notmatch '^\d+\.\d+\.\d+$') { throw 'Release must be a semantic version' }
  $nodeArgs += $Release
}
$metaJson = & node @nodeArgs
if ($LASTEXITCODE -ne 0) { throw 'Generating Inno Setup script failed' }
$meta = $metaJson | ConvertFrom-Json

$iscc = $null
$onPath = Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue
if ($onPath) {
  $iscc = $onPath.Source
} else {
  $candidates = @(
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
    (Join-Path $env:LOCALAPPDATA 'Inno Setup 6\ISCC.exe')
  )
  foreach ($candidate in $candidates) {
    if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
      $iscc = $candidate
      break
    }
  }
}
if (-not $iscc) {
  throw 'Inno Setup 6 (ISCC.exe) not found; install it on the build host (e.g. winget install JRSoftware.InnoSetup)'
}

& $iscc /Q "/O$resolvedAttempt" $meta.iss
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup compilation failed' }

$installerPath = Join-Path $resolvedAttempt ("$($meta.setup_base_name).exe")
$item = Get-Item -LiteralPath $installerPath -Force
if ($item.LinkType -or $item.Length -le 0) {
  throw "Invalid installer output: $installerPath"
}

[ordered]@{
  installer = $item.Name
  installer_sha256 = (Get-FileHash -LiteralPath $installerPath -Algorithm SHA256).Hash.ToLowerInvariant()
  installer_bytes = $item.Length
  source_sha = $meta.source_sha
  version = $meta.version
  signed = $false
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $resolvedAttempt 'installer-result.json')

Write-Output "PASS: Windows installer built ($($item.Name))"

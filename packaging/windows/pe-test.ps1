# Fast Windows packaging validation controls, not an executable qualification.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'pe.ps1')
$Root = Join-Path ([System.IO.Path]::GetTempPath()) ('procraft-pe-test-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $Root | Out-Null
try {
  $Path = Join-Path $Root 'header.bin'
  $bytes = [byte[]]::new(512)
  function Put([int] $At, [byte[]] $Value) { [Buffer]::BlockCopy($Value, 0, $bytes, $At, $Value.Length) }
  Put 0 ([BitConverter]::GetBytes([uint16]0x5A4D))
  Put 0x3C ([BitConverter]::GetBytes([uint32]64))
  Put 64 ([BitConverter]::GetBytes([uint32]0x00004550))
  Put 68 ([BitConverter]::GetBytes([uint16]0x8664))
  Put 84 ([BitConverter]::GetBytes([uint16]240))
  Put 88 ([BitConverter]::GetBytes([uint16]0x20B))
  Put 156 ([BitConverter]::GetBytes([uint16]2))
  [System.IO.File]::WriteAllBytes($Path, $bytes)
  $fields = Get-PeFields $Path
  if ($fields.Machine -ne 0x8664 -or $fields.Subsystem -ne 2) { throw 'wrong x64 identity' }
  Put 68 ([BitConverter]::GetBytes([uint16]0xAA64))
  [System.IO.File]::WriteAllBytes($Path, $bytes)
  if ((Get-PeFields $Path).Machine -ne 0xAA64) { throw 'wrong ARM64 identity' }

  # As in the old ordinal whole-file ASCII search, uppercase only, crossing
  # multiple reads and beginning/ending inside a read.
  $marker = 'VCRUNTIME140.dll'
  $data = [byte[]]::new(200)
  [Buffer]::BlockCopy([Text.Encoding]::ASCII.GetBytes($marker), 0, $data, 17, $marker.Length)
  $data[3] = 255
  [System.IO.File]::WriteAllBytes($Path, $data)
  foreach ($chunk in 1, 3, 16, 17, 18, 31, 200) {
    if (-not (Test-AsciiMarker $Path $marker $chunk)) { throw "missed marker at chunk $chunk" }
  }
  if (Test-AsciiMarker $Path 'vcruntime140.dll' 7) { throw 'changed ordinal matching rule' }
  if (Test-AsciiMarker $Path 'VCRUNTIME140.dllx' 7) { throw 'false match' }
  # A genuinely truncated PE should refuse before any large read.
  $truncated = Join-Path $Root 'short.bin'
  [System.IO.File]::WriteAllBytes($truncated, $bytes[0..100])
  $refused = $false
  try { Get-PeFields $truncated | Out-Null } catch { $refused = $true }
  if (-not $refused) { throw 'truncated PE accepted' }
  Write-Output 'PE controls: architecture/subsystem, bounded cross-chunk ordinal scan, truncation refusal'
} finally { Remove-Item -LiteralPath $Root -Recurse -Force }

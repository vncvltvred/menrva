# Native package validation in bounded memory. Still checks the same ordinal
# ASCII dependency marker as package.ps1's previous whole-file scan.
function Get-PeFields([string] $Path) {
  $stream = [System.IO.File]::OpenRead($Path)
  try {
    $reader = [System.IO.BinaryReader]::new($stream)
    if ($stream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5A4D) { throw "$Path has no DOS header" }
    [void]$stream.Seek(0x3C, [System.IO.SeekOrigin]::Begin)
    $pe = [long]$reader.ReadUInt32()
    if ($pe -lt 64 -or $pe -gt ($stream.Length - 94)) { throw "$Path has a truncated PE header" }
    [void]$stream.Seek($pe, [System.IO.SeekOrigin]::Begin)
    if ($reader.ReadUInt32() -ne 0x00004550) { throw "$Path has no PE signature" }
    $machine = $reader.ReadUInt16()
    [void]$stream.Seek($pe + 20, [System.IO.SeekOrigin]::Begin)
    $optional = $reader.ReadUInt16()
    if ($optional -lt 70 -or $pe + 24 + $optional -gt $stream.Length) { throw "$Path has a truncated PE optional header" }
    [void]$stream.Seek($pe + 24, [System.IO.SeekOrigin]::Begin)
    $magic = $reader.ReadUInt16()
    if ($magic -ne 0x10B -and $magic -ne 0x20B) { throw "$Path has an invalid PE optional header" }
    [void]$stream.Seek($pe + 0x5C, [System.IO.SeekOrigin]::Begin)
    [PSCustomObject]@{ Machine = $machine; Subsystem = $reader.ReadUInt16() }
  } finally { $stream.Dispose() }
}

function Test-AsciiMarker([string] $Path, [string] $Needle, [int] $ChunkSize = 1048576) {
  if ($Needle.Length -eq 0 -or $Needle.Length -gt 256 -or $ChunkSize -lt 1 -or $ChunkSize -gt 1048576) {
    throw 'invalid bounded marker scan'
  }
  $stream = [System.IO.File]::OpenRead($Path)
  try {
    $buffer = [byte[]]::new($ChunkSize)
    $tail = ''
    while (($count = $stream.Read($buffer, 0, $buffer.Length)) -gt 0) {
      $text = $tail + [System.Text.Encoding]::ASCII.GetString($buffer, 0, $count)
      if ($text.IndexOf($Needle, [System.StringComparison]::Ordinal) -ge 0) { return $true }
      # Keep only enough preceding characters for a match crossing a read.
      $tail = $text.Substring([Math]::Max(0, $text.Length - $Needle.Length + 1))
    }
    return $false
  } finally { $stream.Dispose() }
}

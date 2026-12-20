param(
    [Parameter(Mandatory = $true)][string]$Minisign,
    [Parameter(Mandatory = $true)][string]$PublicKey,
    [Parameter(Mandatory = $true)][string]$Executable,
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$TempDirectory
)

$ErrorActionPreference = 'Stop'
if ($Version -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') {
    throw 'Invalid release version.'
}
if ([string]::IsNullOrWhiteSpace($env:MINISIGN_SECRET_KEY) -or
    [string]::IsNullOrEmpty($env:MINISIGN_PASSWORD)) {
    throw 'MINISIGN_SECRET_KEY and MINISIGN_PASSWORD are required for signing.'
}
if ($env:MINISIGN_PASSWORD.Contains("`n") -or $env:MINISIGN_PASSWORD.Contains("`r")) {
    throw 'The signing passphrase must not contain a newline.'
}

$keyFile = Join-Path $TempDirectory ("rusted-signing-" + [guid]::NewGuid().ToString('N') + ".key")
$signature = "$Executable.minisig"
try {
    $stream = [System.IO.File]::Open($keyFile, [System.IO.FileMode]::CreateNew, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
    try {
        $bytes = [System.Text.UTF8Encoding]::new($false).GetBytes($env:MINISIGN_SECRET_KEY)
        $stream.Write($bytes, 0, $bytes.Length)
    } finally {
        $stream.Dispose()
    }

    $comment = "rusted-update-v1 version=$Version target=x86_64-pc-windows-msvc"
    $env:MINISIGN_PASSWORD | & $Minisign -S -s $keyFile -m $Executable -x $signature -t $comment
    if ($LASTEXITCODE -ne 0) { throw 'Signing the release failed.' }
    $verifiedComment = & $Minisign -V -H -Q -p $PublicKey -m $Executable -x $signature
    if ($LASTEXITCODE -ne 0) { throw 'The release signature does not match the public key.' }
    if ($verifiedComment -cne $comment) { throw 'The release signature has unexpected metadata.' }
} finally {
    if (Test-Path -LiteralPath $keyFile) {
        Remove-Item -LiteralPath $keyFile -Force
    }
}

# Installation ou mise a jour du moteur officiel, pour cet utilisateur uniquement.
[CmdletBinding()]
param([switch]$FromSillage)
$ErrorActionPreference = 'Stop'
if (!$FromSillage -and (Get-Process -Name sillage,sillage-* -ErrorAction SilentlyContinue)) {
    throw 'Ferme Spotilight avant la mise a jour.'
}
$engineDir = Join-Path $env:LOCALAPPDATA 'Sillage\engine'
$package = Join-Path $env:TEMP ('sillage-' + [guid]::NewGuid().ToString('N'))
$zip = Join-Path $package 'soloist.zip'
$expanded = Join-Path $package 'extracted'
New-Item -ItemType Directory -Path $package | Out-Null
try {
    $ProgressPreference = "SilentlyContinue"
    Invoke-WebRequest -UseBasicParsing -TimeoutSec 120 -Uri 'https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip' -OutFile $zip
    Expand-Archive -LiteralPath $zip -DestinationPath $expanded
    $binary = Join-Path $expanded 'soloist.exe'
    $signature = Get-AuthenticodeSignature -FilePath $binary
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|,\s*)CN=Spotify AB(,|$)') {
        throw 'Signature de Spotify AB non valide. Installation annulee.'
    }
    New-Item -ItemType Directory -Force -Path $engineDir | Out-Null
    foreach ($name in 'THIRD_PARTY_LICENSES.txt', 'CHANGELOG.md', 'soloist.exe') {
        Copy-Item -LiteralPath (Join-Path $expanded $name) -Destination $engineDir -Force
    }
    Write-Output 'Soloist est pret. Ouvre Spotilight.'
} finally {
    # Ne retirer que les fichiers temporaires connus de cette execution.
    foreach ($file in 'soloist.exe','CHANGELOG.md','THIRD_PARTY_LICENSES.txt') {
        $path = Join-Path $expanded $file
        if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path }
    }
    if (Test-Path -LiteralPath $zip -PathType Leaf) { Remove-Item -LiteralPath $zip }
    foreach ($folder in $expanded,$package) {
        if ((Test-Path -LiteralPath $folder -PathType Container) -and !(Get-ChildItem -LiteralPath $folder -Force)) {
            Remove-Item -LiteralPath $folder
        }
    }
}

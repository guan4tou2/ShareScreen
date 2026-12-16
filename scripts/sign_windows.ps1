param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = 'Stop'
if ($env:SHARESCREEN_STABLE -ne '1') { throw "Stable signing only" }
if (!$env:WINDOWS_PFX_BASE64 -or !$env:WINDOWS_PFX_PASSWORD) { throw "Missing Windows signing certificate" }
$cert = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new(
  [Convert]::FromBase64String($env:WINDOWS_PFX_BASE64), $env:WINDOWS_PFX_PASSWORD,
  [System.Security.Cryptography.X509Certificates.X509KeyStorageFlags]::UserKeySet)
try {
  if (!$cert.HasPrivateKey) { throw "No private key" }
  $null = Set-AuthenticodeSignature -FilePath $File -Certificate $cert -HashAlgorithm SHA256 -TimestampServer 'http://timestamp.digicert.com'
  $signature = Get-AuthenticodeSignature -FilePath $File
  if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or $signature.SignerCertificate.Thumbprint -ne $cert.Thumbprint) {
    throw "Invalid or missing Authenticode signature or timestamp"
  }
} finally { $cert.Dispose() }

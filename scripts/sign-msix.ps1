<#
.SYNOPSIS
  Sign the MSIX that `cargo xtask msix` produces, or create a throwaway
  certificate for trying the pipeline out.

.DESCRIPTION
  Signing is the last step of distribution and stays a maintainer decision: this
  script never imports a certificate into a store and never installs the package.
  It only signs the file and reports what the signature says, so the pipeline can
  be exercised without granting the machine any new trust.

  -CreateTestCertificate writes a self-signed code-signing certificate to the
  output directory as PEM plus PFX. It is for pipeline verification only; a
  release must be signed with a certificate the maintainer owns.

.EXAMPLE
  ./scripts/sign-msix.ps1 -CreateTestCertificate

.EXAMPLE
  ./scripts/build-msix.ps1 -Publisher 'CN=Arca test signing (not for release)'
  ./scripts/sign-msix.ps1 -Pfx target/signing/arca-test.pfx -Password arca-test
#>
[CmdletBinding()]
param(
    [string]$Msix = 'target/msix/Arca.msix',
    [string]$Pfx = '',
    [string]$Password = '',
    [string]$OutputDirectory = 'target/signing',
    [switch]$CreateTestCertificate,
    [switch]$NoTimestamp
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$repository = Split-Path -Parent $PSScriptRoot
$output = if ([System.IO.Path]::IsPathRooted($OutputDirectory)) {
    $OutputDirectory
} else {
    Join-Path $repository $OutputDirectory
}

function Find-OpenSsl {
    $command = Get-Command openssl -ErrorAction SilentlyContinue
    if ($null -eq $command) {
        throw 'openssl was not found on PATH; install it or pass an existing -Pfx.'
    }
    return $command.Source
}

function Find-SignTool {
    $fromPath = Get-Command signtool -ErrorAction SilentlyContinue
    if ($null -ne $fromPath) {
        return $fromPath.Source
    }
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
    if (-not (Test-Path $kits)) {
        throw 'signtool was not found; install the Windows SDK signing tools.'
    }
    $candidate = Get-ChildItem -Path $kits -Filter signtool.exe -Recurse -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -like '*\x64\signtool.exe' } |
        Sort-Object FullName -Descending |
        Select-Object -First 1
    if ($null -eq $candidate) {
        throw 'signtool was not found under the Windows SDK.'
    }
    return $candidate.FullName
}

if ($CreateTestCertificate) {
    if (-not (Test-Path $output)) {
        New-Item -ItemType Directory -Path $output -Force | Out-Null
    }
    $openssl = Find-OpenSsl
    $key = Join-Path $output 'arca-test.key.pem'
    $certificate = Join-Path $output 'arca-test.cert.pem'
    $pkcs12 = Join-Path $output 'arca-test.pfx'
    $passphrase = if ($Password) { $Password } else { 'arca-test' }

    & $openssl req -x509 -newkey rsa:3072 -nodes -keyout $key -out $certificate `
        -days 90 -subj '/CN=Arca test signing (not for release)' `
        -addext 'extendedKeyUsage=codeSigning' -addext 'keyUsage=digitalSignature'
    if ($LASTEXITCODE -ne 0) { throw "openssl req failed with $LASTEXITCODE" }

    & $openssl pkcs12 -export -inkey $key -in $certificate -out $pkcs12 -passout "pass:$passphrase"
    if ($LASTEXITCODE -ne 0) { throw "openssl pkcs12 failed with $LASTEXITCODE" }

    Write-Output "test certificate: $certificate"
    Write-Output "test private key: $key"
    Write-Output "test package signing key: $pkcs12 (password: $passphrase)"
    Write-Output 'Nothing was imported into a certificate store and nothing was installed.'
    exit 0
}

if (-not $Pfx) {
    throw 'Pass -Pfx with the signing key, or -CreateTestCertificate to make a throwaway one.'
}

$package = if ([System.IO.Path]::IsPathRooted($Msix)) { $Msix } else { Join-Path $repository $Msix }
$key = if ([System.IO.Path]::IsPathRooted($Pfx)) { $Pfx } else { Join-Path $repository $Pfx }
if (-not (Test-Path $package)) {
    throw "no package at $package; run 'cargo run -p xtask --locked -- msix' first."
}
if (-not (Test-Path $key)) {
    throw "no signing key at $key."
}

$signtool = Find-SignTool
$signArguments = @('sign', '/fd', 'SHA256', '/f', $key)
if ($Password) {
    $signArguments += @('/p', $Password)
}
if (-not $NoTimestamp) {
    $signArguments += @('/tr', 'http://timestamp.digicert.com', '/td', 'SHA256')
}
$signArguments += $package

& $signtool @signArguments
if ($LASTEXITCODE -ne 0) { throw "signtool sign failed with $LASTEXITCODE" }
Write-Output "signed: $package"

# /pa turns on the default authenticode policy, so an untrusted self-signed chain
# reports exactly that instead of pretending the package is trusted.
& $signtool verify /pa /v $package
$verifyExit = $LASTEXITCODE
if ($verifyExit -eq 0) {
    Write-Output 'verify: signature and chain accepted by this machine.'
} else {
    Write-Output "verify: signature present, but this machine does not trust its chain (exit $verifyExit)."
    Write-Output 'Installing still requires a certificate the device trusts; that is a maintainer decision.'
}
exit $verifyExit
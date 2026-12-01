# Build the Microsoft Store package (MSIX) from target\release\windyland.exe.
#   .\build-store.ps1 [-OutDir <folder>] [-TestSign]
# Needs makeappx.exe (Windows SDK, or the Microsoft.Windows.SDK.BuildTools
# NuGet package unzipped to %LOCALAPPDATA%\Programs\msix-tools).
# The Store signs the package itself, so the upload stays unsigned. -TestSign
# signs a copy with a throwaway certificate, only for trying it on this PC.
param(
    [string]$OutDir = (Join-Path $PSScriptRoot 'target\store'),
    [switch]$TestSign,
    [string]$IdentityFile = (Join-Path $PSScriptRoot 'installer\store\identity.json')
)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$targetDir = Join-Path $root 'target'
try { $targetDir = (cargo metadata --format-version 1 --no-deps --manifest-path (Join-Path $root 'Cargo.toml') | ConvertFrom-Json).target_directory } catch {}
$exe = Join-Path $targetDir 'release\windyland.exe'
if (-not (Test-Path $exe)) { throw "Build first: $exe is missing" }

function Find-Tool($name) {
    $dirs = @("$env:LOCALAPPDATA\Programs\msix-tools", "${env:ProgramFiles(x86)}\Windows Kits\10\bin")
    foreach ($d in $dirs) {
        if (Test-Path $d) {
            $t = Get-ChildItem $d -Recurse -Filter $name -EA 0 | Where-Object { $_.FullName -match '\\x64\\' } | Sort-Object FullName -Descending | Select-Object -First 1
            if ($t) { return $t.FullName }
        }
    }
    throw "$name not found (Windows SDK build tools)"
}
$makeappx = Find-Tool 'makeappx.exe'

# Identity from Partner Center; version from Cargo.toml (Store needs x.y.z.0).
$id = Get-Content $IdentityFile -Raw | ConvertFrom-Json
if ($id.identity_name -like 'FILL_ME*' -or $id.publisher -like 'FILL_ME*') { throw 'Fill installer\store\identity.json from Partner Center first' }
$ver = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$v4 = "$ver.0"

$stage = Join-Path $OutDir 'stage'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $stage 'Assets') | Out-Null
Copy-Item $exe (Join-Path $stage 'windyland.exe')

# Tile and logo images from assets\windyland.png.
$py = "$env:LOCALAPPDATA\Programs\Python\Python312\python.exe"
if (-not (Test-Path $py)) { $py = 'python' }
& $py (Join-Path $root 'installer\store\make_logos.py') (Join-Path $root 'assets\windyland.png') (Join-Path $stage 'Assets')
if ($LASTEXITCODE -ne 0) { throw 'make_logos.py failed' }

$xml = Get-Content (Join-Path $root 'installer\store\AppxManifest.xml') -Raw
$xml = $xml.Replace('{{IDENTITY_NAME}}', $id.identity_name).Replace('{{PUBLISHER}}', [Security.SecurityElement]::Escape($id.publisher)).Replace('{{PUBLISHER_DISPLAY_NAME}}', [Security.SecurityElement]::Escape($id.publisher_display_name)).Replace('{{VERSION}}', $v4)
[IO.File]::WriteAllText((Join-Path $stage 'AppxManifest.xml'), $xml, (New-Object Text.UTF8Encoding $false))

$msix = Join-Path $OutDir "WindyLand-$ver.msix"
& $makeappx pack /d $stage /p $msix /o /h SHA256 | Out-Null
if ($LASTEXITCODE -ne 0) { & $makeappx pack /d $stage /p $msix /o /h SHA256; throw 'makeappx failed' }
"Store package: $msix"

if ($TestSign) {
    $signtool = Find-Tool 'signtool.exe'
    $test = Join-Path $OutDir "WindyLand-$ver-test.msix"
    Copy-Item $msix $test -Force
    $cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Subject -eq $id.publisher -and $_.FriendlyName -eq 'WindyLand test signing' } | Select-Object -First 1
    if (-not $cert) {
        $cert = New-SelfSignedCertificate -Type Custom -Subject $id.publisher -KeyUsage DigitalSignature -FriendlyName 'WindyLand test signing' -CertStoreLocation Cert:\CurrentUser\My -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
    }
    & $signtool sign /fd SHA256 /sha1 $cert.Thumbprint $test | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'signtool failed' }
    $cer = Join-Path $OutDir 'WindyLand-test.cer'
    Export-Certificate -Cert $cert -FilePath $cer | Out-Null
    "Test package: $test (trust $cer in Local Machine > Trusted People to install it)"
}

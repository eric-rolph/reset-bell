# Builds dist\reset-bell-store.msix for upload to Partner Center, which signs it.
# Name, Publisher and PublisherName must match Partner Center > Product identity.
param(
    [string]$Name = 'ResetBell.Test',
    [string]$Publisher = 'CN=Reset Bell Test',
    [string]$PublisherName = 'Reset Bell Test'
)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot\..\.."
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$tools = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1 -ExpandProperty DirectoryName

cargo build --release --locked
if ($LASTEXITCODE) { throw 'the build failed' }

$layout = 'dist\store'
if (Test-Path $layout) { Remove-Item $layout -Recurse }
New-Item -ItemType Directory "$layout\images" | Out-Null
Copy-Item target\release\reset-bell.exe $layout
Copy-Item packaging\windows-store\images\*.png "$layout\images"
$manifest = Get-Content packaging\windows-store\AppxManifest.xml -Raw
foreach ($value in @{ NAME = $Name; PUBLISHER = $Publisher; PUBLISHERNAME = $PublisherName; VERSION = $version }.GetEnumerator()) {
    $manifest = $manifest.Replace("@$($value.Key)@", [Security.SecurityElement]::Escape($value.Value))
}
[IO.File]::WriteAllText("$PWD\$layout\AppxManifest.xml", $manifest)

# The index lets Windows pick the right icon size for each place.
& "$tools\makepri.exe" createconfig /cf dist\priconfig.xml /dq en-US /o | Out-Null
# By default this splits large icons into separate packages, which a single package never loads.
$config = [xml](Get-Content dist\priconfig.xml)
$config.resources.RemoveChild($config.resources.packaging) | Out-Null
$config.Save("$PWD\dist\priconfig.xml")
& "$tools\makepri.exe" new /pr $layout /cf dist\priconfig.xml /of "$layout\resources.pri" /mn "$layout\AppxManifest.xml" /o | Out-Null
if ($LASTEXITCODE) { throw 'makepri failed' }
& "$tools\makeappx.exe" pack /d $layout /p dist\reset-bell-store.msix /o | Select-Object -Last 1
if ($LASTEXITCODE) { throw 'makeappx failed' }
Get-Item dist\reset-bell-store.msix | Select-Object Name, Length

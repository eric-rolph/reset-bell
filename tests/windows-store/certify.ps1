# Runs Microsoft's Windows App Certification Kit, which the Store also runs on every submission.
# For throwaway CI machines only: it trusts a new certificate so that the test package installs.
param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
$Package = (Resolve-Path $Package).Path
$kits = "${env:ProgramFiles(x86)}\Windows Kits\10"
$signtool = Get-ChildItem "$kits\bin\10.*\x64\signtool.exe" | Select-Object -Last 1 -ExpandProperty FullName

$certificate = New-SelfSignedCertificate -Type Custom -Subject 'CN=Reset Bell Test' -KeyUsage DigitalSignature `
    -CertStoreLocation Cert:\CurrentUser\My -TextExtension '2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}'
Export-Certificate -Cert $certificate -FilePath test.cer | Out-Null
Import-Certificate test.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
& $signtool sign /q /fd SHA256 /sha1 $certificate.Thumbprint $Package
if ($LASTEXITCODE) { throw 'signing the test package failed' }

$report = "$PWD\report.xml"
& "$kits\App Certification Kit\appcert.exe" reset | Out-Null
& "$kits\App Certification Kit\appcert.exe" test -appxpackagepath $Package -reportoutputpath $report | Select-Object -Last 5
if (-not (Test-Path $report)) { throw 'the certification kit wrote no report' }
$result = ([xml](Get-Content $report)).REPORT
foreach ($test in $result.SelectNodes('//TEST')) {
    $outcome = $test.RESULT.InnerText
    '{0,-8} {1}{2}' -f $outcome, $test.NAME, ($test.OPTIONAL -eq 'TRUE' ? ' (optional)' : '')
    if ($outcome -notin 'PASS', 'NOT_APPLICABLE') { $test.SelectNodes('.//MESSAGE') | ForEach-Object { "         $($_.TEXT)" } }
}
"Overall: $($result.OVERALL_RESULT)"
if ($result.OVERALL_RESULT -ne 'PASS') { exit 1 }

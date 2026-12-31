<#
Makes the installer: a normal Windows package (.msi) that installs for one user and never
asks for administrator rights. It only uses parts of Windows, so there is nothing to download.

    powershell -ExecutionPolicy Bypass -File packaging/msi.ps1 -Program target/release/AnyBattery.exe -Out AnyBattery-x64.msi
#>
param(
    [Parameter(Mandatory)][string]$Program,
    [Parameter(Mandatory)][string]$Out,
    [ValidateSet('x64', 'Arm64')][string]$Architecture = 'x64'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$program = (Resolve-Path $Program).Path
$out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)
$info = (Get-Item $program).VersionInfo
$name, $author, $version = $info.ProductName, $info.CompanyName, $info.ProductVersion

# Never change this one: it tells Windows that a new version replaces the old one.
$upgradeCode = '{6D0B1B52-0C5C-4E55-9C1E-7C3C5B6B5A11}'
# These depend on the contents: the same files always give the same codes, and another build of the
# same version is a different product for Windows, which replaces the one that is installed.
function New-Code([byte[]]$seed) {
    $hash = [Security.Cryptography.SHA256]::Create().ComputeHash($seed)
    "{$([guid]::new([byte[]]$hash[0..15]))}".ToUpper()
}
$content = ($program, "$root\LICENSE", $PSCommandPath | ForEach-Object { (Get-FileHash $_).Hash }) -join ' '
$productCode = New-Code ([Text.Encoding]::UTF8.GetBytes("$name $version $Architecture $content"))
$packageCode = New-Code ([Text.Encoding]::UTF8.GetBytes($content))

$files = @(
    @{ Key = 'Program'; Path = $program; Name = "ANYBAT~1.EXE|$name.exe"; Version = "$version.0"; Language = '1033' }
    @{ Key = 'License'; Path = "$root\LICENSE"; Name = 'LICENSE.txt'; Version = $null; Language = $null }
)

# ---- compressed files
$work = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid())
New-Item -ItemType Directory $work | Out-Null
$list = @('.Set CabinetNameTemplate=files.cab', '.Set DiskDirectory1=.', '.Set CompressionType=LZX', '.Set CompressionMemory=21',
    '.Set MaxDiskSize=0', '.Set RptFileName=report', '.Set InfFileName=inf')
# Short names only: makecab does not understand accents, and the folders of the user can have them.
$list += $files | ForEach-Object { Copy-Item $_.Path "$work\$($_.Key)"; $_.Key }
Set-Content "$work\list.txt" $list -Encoding ascii
Push-Location $work
& "$env:SystemRoot\System32\makecab.exe" /V0 /F list.txt | Out-Null
Pop-Location
if ($LASTEXITCODE) { throw 'makecab failed' }

# ---- database
$installer = New-Object -ComObject WindowsInstaller.Installer
function Invoke-Member($object, $member, $arguments, $kind = 'InvokeMethod') {
    $object.GetType().InvokeMember($member, $kind, $null, $object, $arguments)
}
if (Test-Path $out) { Remove-Item $out }
$database = Invoke-Member $installer OpenDatabase @($out, 3)

function Add-Table($table, $columns, $rows) {
    $keys = ($columns | Where-Object { $_ -match '\*' }) -replace '\s.*' | ForEach-Object { "``$_``" }
    $define = $columns | ForEach-Object { $n, $type = ($_ -replace '\*') -split ' ', 2; "``$n`` $type" }
    $view = Invoke-Member $database OpenView @("CREATE TABLE ``$table`` ($($define -join ', ') PRIMARY KEY $($keys -join ', '))")
    Invoke-Member $view Execute $null; Invoke-Member $view Close $null
    $names = $columns | ForEach-Object { "``$(($_ -split ' ')[0])``" }
    foreach ($row in $rows) {
        $record = Invoke-Member $installer CreateRecord @($names.Count)
        for ($i = 0; $i -lt $names.Count; $i++) {
            $value = $row[$i]
            if ($value -is [int]) { Invoke-Member $record IntegerData @(($i + 1), $value) SetProperty }
            elseif ($value -is [IO.FileInfo]) { Invoke-Member $record SetStream @(($i + 1), $value.FullName) }
            elseif ($null -ne $value) { Invoke-Member $record StringData @(($i + 1), [string]$value) SetProperty }
        }
        $marks = (@('?') * $names.Count) -join ', '
        $view = Invoke-Member $database OpenView @("INSERT INTO ``$table`` ($($names -join ', ')) VALUES ($marks)")
        Invoke-Member $view Execute @($record); Invoke-Member $view Close $null
    }
}

Add-Table Property @('Property CHAR(72) NOT NULL *', 'Value CHAR(0) NOT NULL LOCALIZABLE') @(
    @('ProductCode', $productCode), @('UpgradeCode', $upgradeCode), @('ProductName', $name), @('ProductVersion', $version),
    @('Manufacturer', $author), @('ProductLanguage', '1033'), @('ARPPRODUCTICON', 'app.ico'), @('ARPNOMODIFY', '1'), @('ARPNOREPAIR', '1'),
    @('ARPURLINFOABOUT', "https://github.com/$author/$name"), @('SecureCustomProperties', 'OLDER;NEWER'), @('REBOOT', 'ReallySuppress'),
    @('MSIRESTARTMANAGERCONTROL', 'Disable'))

Add-Table Directory @('Directory CHAR(72) NOT NULL *', 'Directory_Parent CHAR(72)', 'DefaultDir CHAR(255) NOT NULL LOCALIZABLE') @(
    @('TARGETDIR', $null, 'SourceDir'), @('LocalAppDataFolder', 'TARGETDIR', '.'), @('ProgramsFolder', 'LocalAppDataFolder', 'Programs'),
    @('INSTALLDIR', 'ProgramsFolder', "ANYBAT~1|$name"), @('ProgramMenuFolder', 'TARGETDIR', '.'))

# 4: the key is a registry value, as it has to be for things that belong to one user. 256: 64 bits.
Add-Table Component @('Component CHAR(72) NOT NULL *', 'ComponentId CHAR(38)', 'Directory_ CHAR(72) NOT NULL', 'Attributes SHORT NOT NULL',
    'Condition CHAR(255)', 'KeyPath CHAR(72)') @(, @('Main', '{3C1C2A0E-6F0B-4B0D-8B63-0F9A5E1D7A21}', 'INSTALLDIR', 260, $null, 'Mark'))
Add-Table Feature @('Feature CHAR(38) NOT NULL *', 'Feature_Parent CHAR(38)', 'Title CHAR(64) LOCALIZABLE', 'Description CHAR(255) LOCALIZABLE',
    'Display SHORT', 'Level SHORT NOT NULL', 'Directory_ CHAR(72)', 'Attributes SHORT NOT NULL') @(, @('Main', $null, $name, $null, 1, 1, 'INSTALLDIR', 0))
Add-Table FeatureComponents @('Feature_ CHAR(38) NOT NULL *', 'Component_ CHAR(72) NOT NULL *') @(, @('Main', 'Main'))

$sequence = 0
Add-Table File @('File CHAR(72) NOT NULL *', 'Component_ CHAR(72) NOT NULL', 'FileName CHAR(255) NOT NULL LOCALIZABLE', 'FileSize LONG NOT NULL',
    'Version CHAR(72)', 'Language CHAR(20)', 'Attributes SHORT', 'Sequence SHORT NOT NULL') @($files | ForEach-Object {
        $sequence++; , @($_.Key, 'Main', $_.Name, [int](Get-Item $_.Path).Length, $_.Version, $_.Language, 512, $sequence) })
Add-Table Media @('DiskId SHORT NOT NULL *', 'LastSequence SHORT NOT NULL', 'DiskPrompt CHAR(64) LOCALIZABLE', 'Cabinet CHAR(255)',
    'VolumeLabel CHAR(32)', 'Source CHAR(72)') @(, @(1, $sequence, $null, '#files.cab', $null, $null))
Add-Table Registry @('Registry CHAR(72) NOT NULL *', 'Root SHORT NOT NULL', 'Key CHAR(255) NOT NULL LOCALIZABLE', 'Name CHAR(255) LOCALIZABLE',
    'Value CHAR(0) LOCALIZABLE', 'Component_ CHAR(72) NOT NULL') @(, @('Mark', 1, "Software\$name", 'Folder', '[INSTALLDIR]', 'Main'))
Add-Table RemoveFile @('FileKey CHAR(72) NOT NULL *', 'Component_ CHAR(72) NOT NULL', 'FileName CHAR(255) LOCALIZABLE', 'DirProperty CHAR(72) NOT NULL',
    'InstallMode SHORT NOT NULL') @(, @('Folder', 'Main', $null, 'INSTALLDIR', 2))
Add-Table Shortcut @('Shortcut CHAR(72) NOT NULL *', 'Directory_ CHAR(72) NOT NULL', 'Name CHAR(128) NOT NULL LOCALIZABLE', 'Component_ CHAR(72) NOT NULL',
    'Target CHAR(72) NOT NULL', 'Arguments CHAR(255)', 'Description CHAR(255) LOCALIZABLE', 'Hotkey SHORT', 'Icon_ CHAR(72)', 'IconIndex SHORT',
    'ShowCmd SHORT', 'WkDir CHAR(72)') @(, @('Start', 'ProgramMenuFolder', "ANYBAT~1|$name", 'Main', "[INSTALLDIR]$name.exe", $null,
        'Battery level of your wireless devices', $null, $null, $null, 1, 'INSTALLDIR'))
Add-Table Icon @('Name CHAR(72) NOT NULL *', 'Data OBJECT NOT NULL') @(, @('app.ico', (Get-Item "$root\assets\app.ico")))

# 769: move to this version from any older one, or from another build of the same. 2: only look.
Add-Table Upgrade @('UpgradeCode CHAR(38) NOT NULL *', 'VersionMin CHAR(20) *', 'VersionMax CHAR(20) *', 'Language CHAR(255) *', 'Attributes LONG NOT NULL *',
    'Remove CHAR(255)', 'ActionProperty CHAR(72) NOT NULL') @(
    @($upgradeCode, '0.0.0', $version, $null, 769, $null, 'OLDER'), @($upgradeCode, $version, $null, $null, 2, $null, 'NEWER'))
Add-Table LaunchCondition @('Condition CHAR(255) NOT NULL *', 'Description CHAR(255) NOT NULL LOCALIZABLE') @(
    , @('Installed OR NOT NEWER', "A newer version of $name is already installed."))

# Running the same package again repairs it. 51: give a value to a property.
# The program does the rest itself. 82: run it, wait, and go on if it fails. 210: run it and do not wait.
Add-Table CustomAction @('Action CHAR(72) NOT NULL *', 'Type SHORT NOT NULL', 'Source CHAR(72)', 'Target CHAR(255)') @(
    @('Repair', 51, 'REINSTALL', 'ALL'), @('Quit', 82, 'Program', '/quit'), @('Clean', 82, 'Program', '/uninstall'),
    @('Start', 210, 'Program', '/installed'), @('StartAgain', 210, 'Program', $null), @('StartQuiet', 210, 'Program', '/background'))
$sequenceColumns = @('Action CHAR(72) NOT NULL *', 'Condition CHAR(255)', 'Sequence SHORT')
Add-Table InstallExecuteSequence $sequenceColumns @(
    @('FindRelatedProducts', $null, 25), @('LaunchConditions', $null, 100), @('Repair', 'Installed AND NOT REMOVE AND NOT REINSTALL', 150), @('CostInitialize', $null, 800), @('FileCost', $null, 900),
    @('CostFinalize', $null, 1000), @('MigrateFeatureStates', $null, 1200),
    @('Quit', 'Installed OR OLDER', 1390), @('Clean', 'REMOVE="ALL" AND NOT UPGRADINGPRODUCTCODE', 1395),
    @('InstallValidate', $null, 1400), @('RemoveExistingProducts', $null, 1450), @('InstallInitialize', $null, 1500),
    @('ProcessComponents', $null, 1600), @('UnpublishFeatures', $null, 1800), @('RemoveRegistryValues', $null, 2600),
    @('RemoveShortcuts', $null, 3200), @('RemoveFiles', $null, 3500), @('InstallFiles', $null, 4000), @('CreateShortcuts', $null, 4500),
    @('WriteRegistryValues', $null, 5000), @('RegisterUser', $null, 6000), @('RegisterProduct', $null, 6100), @('PublishFeatures', $null, 6300),
    @('PublishProduct', $null, 6400), @('InstallFinalize', $null, 6600),
    @('Start', 'NOT Installed AND NOT OLDER AND UILevel > 2', 6700),
    @('StartAgain', 'NOT REMOVE AND (Installed OR OLDER) AND UILevel > 2', 6705), @('StartQuiet', 'NOT REMOVE AND UILevel = 2 AND (Installed OR OLDER)', 6710))
Add-Table InstallUISequence $sequenceColumns @(
    @('FindRelatedProducts', $null, 25), @('LaunchConditions', $null, 100), @('Repair', 'Installed AND NOT REMOVE AND NOT REINSTALL', 150), @('CostInitialize', $null, 800), @('FileCost', $null, 900),
    @('CostFinalize', $null, 1000), @('MigrateFeatureStates', $null, 1200), @('ExecuteAction', $null, 1300))

$view = Invoke-Member $database OpenView @('SELECT `Name`, `Data` FROM `_Streams`')
$record = Invoke-Member $installer CreateRecord @(2)
Invoke-Member $record StringData @(1, 'files.cab') SetProperty
Invoke-Member $record SetStream @(2, "$work\files.cab")
Invoke-Member $view Execute $null; Invoke-Member $view Modify @(3, $record); Invoke-Member $view Close $null

# 7: platform and language. 9: package. 14: version of the installer. 15: compressed (2), without administrator rights (8).
$summary = Invoke-Member $database SummaryInformation @(20) GetProperty
@{ 2 = 'Installation Database'; 3 = $name; 4 = $author; 5 = 'Installer'; 6 = 'Battery level of your wireless devices'; 7 = "$Architecture;1033"
    9 = $packageCode; 14 = 500; 15 = 10; 18 = $name; 19 = 2 }.GetEnumerator() | ForEach-Object { Invoke-Member $summary Property @($_.Key, $_.Value) SetProperty }
Invoke-Member $summary Persist $null
Invoke-Member $database Commit $null

$summary = $record = $view = $database = $installer = $null
[GC]::Collect(); [GC]::WaitForPendingFinalizers()
Remove-Item $work -Recurse
"$out  $([math]::Round((Get-Item $out).Length / 1KB)) KB  $name $version $Architecture  $productCode"

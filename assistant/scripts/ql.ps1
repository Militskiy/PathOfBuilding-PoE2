[CmdletBinding(DefaultParameterSetName='History',PositionalBinding=$false)]
param(
    [string] $League,
    [Parameter(ParameterSetName='History')][ValidateRange(1,2147483647)][int] $Last,
    [Parameter(ParameterSetName='File',Mandatory)][string] $File,
    [switch] $Private,
    [string] $DataFolder
)
$ErrorActionPreference='Stop'
$program=Join-Path $PSScriptRoot 'pob2-optimizer.exe'
if (-not (Test-Path -LiteralPath $program)) {
    $program=Join-Path $PSScriptRoot '..\target\release\pob2-optimizer.exe'
}
$options=@('quick-loot','--chat')
if ($DataFolder) { $options+=@('--home',$DataFolder) }
if ($League) { $options+=@('--league',$League) }
if ($File) { $options+=@('--file',(Get-Item -LiteralPath $File).FullName) }
else { $options+='--history'; if ($Last) { $options+=@('--last',$Last) } }
if ($Private) { $options+='--private' } else { $options+='--record' }
& $program @options | Out-String -Stream
exit $LASTEXITCODE

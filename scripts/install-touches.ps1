# What the installer code of one plugin mentions: registry keys, services, tasks, processes, paths.
# Read only, nothing is executed. A search of the source, not a simulation: read the file before relying on it.
#   install-touches.ps1 topbar
param([Parameter(Mandatory)][ValidateSet('explorer', 'search', 'session', 'taskmgr', 'tools', 'topbar', 'trial')][string]$Name)
$root = Split-Path $PSScriptRoot
$files = @("$root\src\install\$Name.rs") + @(Get-ChildItem "$root\src\install\$Name\*.rs" -ErrorAction SilentlyContinue | ForEach-Object FullName)
$kinds = [ordered]@{
    'Registry'            = 'HK(LM|CU|CR|U)\\|"reg"|reg_(set|add|delete|dword|str)|reg::'
    'Services'            = '"sc"|svc::|service'
    'Scheduled tasks'     = 'Task \{|task::|schtasks'
    'Processes'           = 'taskkill|Command::new|\brun\("'
    'Files and shortcuts' = 'shortcut\(|start_lnk|fs::(copy|write|remove|rename|create)|\bput\('
}
foreach ($k in $kinds.Keys) {
    "== $k"
    Select-String -Path $files -Pattern $kinds[$k] | Where-Object { $_.Line -notmatch '^\s*//' } |
        ForEach-Object { '  {0}:{1}  {2}' -f $_.Filename, $_.LineNumber, $_.Line.Trim() }
}

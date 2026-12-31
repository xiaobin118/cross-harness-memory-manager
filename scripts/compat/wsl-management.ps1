#requires -Version 7.0
# Test Windows -> WSL management only. No harness, model or host settings.
# ./scripts/compat/wsl-management.ps1 -Chm ./target/release/chm.exe -Distribution Ubuntu -LinuxChm /opt/chm/bin/chm
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Chm,
    [Parameter(Mandatory)][ValidatePattern('^[A-Za-z0-9][A-Za-z0-9._-]*$')][string]$Distribution,
    [Parameter(Mandatory)][ValidatePattern('^/[^\r\n]+$')][string]$LinuxChm
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw 'This probe requires Windows and WSL.' }
$windowsCli = (Get-Item -LiteralPath $Chm).FullName
$wsl = Join-Path $env:SystemRoot 'System32/wsl.exe'
$utf8 = [Text.UTF8Encoding]::new($false, $true)

function Assert-Probe([bool]$Condition, [string]$Label) {
    if (-not $Condition) { throw "WSL management check failed ($Label)" }
}

# ArgumentList preserves spaces and Unicode. The data key is binary, never
# converted to text or passed through PowerShell's newline-adding pipeline.
function Invoke-ProbeProcess([string]$Exe, [string[]]$Arguments, [byte[]]$Bytes) {
    $start = [Diagnostics.ProcessStartInfo]::new($Exe)
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardInputEncoding = $utf8
    $start.StandardOutputEncoding = $utf8
    $start.StandardErrorEncoding = [Text.Encoding]::UTF8
    $null = $start.Environment.Remove('WSLENV')
    foreach ($arg in $Arguments) { $start.ArgumentList.Add($arg) }
    $child = [Diagnostics.Process]::Start($start)
    try {
        $stdout = $child.StandardOutput.ReadToEndAsync()
        $stderr = $child.StandardError.ReadToEndAsync()
        if ($Bytes) { $child.StandardInput.BaseStream.Write($Bytes, 0, $Bytes.Length) }
        $child.StandardInput.Close()
        if (-not $child.WaitForExit(60000)) {
            $child.Kill($true)
            throw "WSL management timeout ($stage)"
        }
        # Never print raw child output or diagnostic paths on failure.
        $null = $stderr.GetAwaiter().GetResult()
        Assert-Probe ($child.ExitCode -eq 0) "$stage, exit $($child.ExitCode)"
        return $stdout.GetAwaiter().GetResult()
    } finally {
        $child.Dispose()
    }
}

function Invoke-Guest([string[]]$Command, [byte[]]$Bytes) {
    $prefix = @('--distribution', $Distribution, '--cd', '/', '--exec')
    Invoke-ProbeProcess $wsl ($prefix + $Command) $Bytes
}

function Write-Fixture([string]$Path, [string]$Body) {
    $written = Invoke-Guest @('/usr/bin/tee', '--', $Path) $utf8.GetBytes($Body)
    Assert-Probe ($written -ceq $Body) 'fixture bytes'
}

function Invoke-Memory([string[]]$Command) {
    $arguments = @('wsl', '--distribution', $Distribution, '--cli', $LinuxChm,
        '--home', $guestHome, '--', '--state-dir', $state, '--json', 'memory') + $Command
    $bytes = $null
    if ($Command -contains '--query-stdin') {
        $bytes = $utf8.GetBytes('orchard')
    }
    if (($Command[0] -eq 'agent' -and $Command[1] -eq 'manage') -or
        $Command[0] -in @('search','projection','apply','undo')) {
        $arguments += '--key-stdin'
        $bytes = $key
    }
    $text = Invoke-ProbeProcess $windowsCli $arguments $bytes
    Assert-Probe (-not $text.Contains('sealedorchard')) 'sealed body never returned'
    try { $result = ConvertFrom-Json -InputObject $text }
    catch { throw "Invalid CHM JSON ($stage)" }
    Assert-Probe ($result.schema_version -eq 1) 'response schema'
    return $result
}

$stage = 'temporary directory'
$lab = (Invoke-Guest @('/usr/bin/mktemp', '-d', '/tmp/chm-wsl.XXXXXXXXXX')).TrimEnd("`r","`n")
# Only this exact mktemp result is eligible for cleanup, even after failure.
Assert-Probe ($lab -cmatch '\A/tmp/chm-wsl\.[a-zA-Z0-9]{10}\z') 'private temporary directory'
$key = [byte[]]::new(32)
try {
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($key) } finally { $rng.Dispose() }
    $stage = 'fixtures'
    $guestHome = "$lab/home"
    $state = "$lab/state"
    $workspace = "$lab/果园 workspace"
    $dsh = "$workspace/.dsh/memory"
    $profileDir = "$guestHome/.dsh/memory"
    $claude = "$guestHome/.claude/projects/orchard/memory"
    $codex = "$guestHome/.codex/memories"
    $target = "$lab/owned-output"
    $null = Invoke-Guest @('/usr/bin/mkdir','-p','--',$dsh,$profileDir,$claude,$codex,$target)
    Write-Fixture "$dsh/topic.md" "orchard initial`n"
    Write-Fixture "$claude/shared.md" "pear source`n"
    Write-Fixture "$codex/MEMORY.md" "sealedorchard`n"
    Write-Fixture "$profileDir/profile.md" "inventory only`n"

    $stage = 'discover'
    $locations = @('--workspace',$workspace,'--depth','0','--claude-memory',$claude)
    $inventory = (Invoke-Memory (@('discover') + $locations)).discovery
    Assert-Probe (-not $inventory.truncated -and $inventory.warnings.Count -eq 0) 'complete inventory'
    Assert-Probe ($inventory.candidates.Count -eq 4) 'exact inventory'
    $paths = [ordered]@{dsh=$dsh; claude=$claude; codex=$codex}
    $accept = @()
    foreach ($name in $paths.Keys) {
        $row = @($inventory.candidates | Where-Object { $_.path -ceq $paths[$name] })
        Assert-Probe ($row.Count -eq 1 -and $row[0].harness -ceq $name -and $row[0].supported -eq 1) $name
        $access = if ($name -eq 'codex') { 'sealed' } else { 'read-only' }
        Assert-Probe ($row[0].access -ceq $access -and $row[0].id) "$name policy"
        $accept += @('--accept',$row[0].id)
    }
    $ignored = @($inventory.candidates | Where-Object { $_.path -ceq $profileDir })
    Assert-Probe ($ignored.Count -eq 1 -and $ignored[0].access -eq 'inventory-only') 'global excluded'

    $stage = 'agent manage'
    $scope = @('--project','orchard')
    $manage = @('agent','manage') + $scope
    $initial = (Invoke-Memory ($manage + $locations + $accept)).management
    Assert-Probe ($initial.roots.Count -eq 3 -and $initial.items.Count -eq 3) 'approved roots only'
    $roots = (Invoke-Memory @('root','list')).roots
    Assert-Probe ($roots.Count -eq 3) 'registered roots'
    foreach ($name in $paths.Keys) {
        $matching = @($roots | Where-Object { $_.path -ceq $paths[$name] -and $_.harness -ceq $name })
        Assert-Probe ($matching.Count -eq 1) "$name registration"
    }
    $first = (Invoke-Memory (@('load-status') + $scope)).items
    Assert-Probe ($first.Count -eq 3 -and @($first | Where-Object version -ne 1).Count -eq 0) 'initial versions'
    $restricted = ($first | Where-Object harness -eq 'codex').memory_id
    Assert-Probe (($initial.items | Where-Object memory_id -eq $restricted).next -eq 'keep-private') 'sealed Codex'

    $stage = 'refresh'
    $revision = "orchard revised 缓存`n"
    Write-Fixture "$dsh/topic.md" $revision
    $refresh = (Invoke-Memory $manage).management
    Assert-Probe ($refresh.scan.gaps.Count -eq 0 -and $refresh.roots.Count -eq 3) 'complete scan'
    foreach ($root in $refresh.roots) {
        Assert-Probe ($root.scanned -and !$root.dirty -and !$root.gap -and $root.pending -eq 0) 'clean capture'
    }
    $current = (Invoke-Memory (@('load-status') + $scope)).items
    Assert-Probe ($current.Count -eq 3) 'refreshed source count'
    foreach ($before in $first) {
        $after = @($current | Where-Object source_id -eq $before.source_id)
        $version = if ($before.harness -eq 'dsh') { 2 } else { 1 }
        Assert-Probe ($after.Count -eq 1 -and $after[0].memory_id -ceq $before.memory_id -and
            $after[0].version -eq $version) 'stable source and memory IDs'
    }
    $memory = ($first | Where-Object harness -eq 'dsh').memory_id
    $stage = 'diagnose and search'
    $items = (Invoke-Memory (@('diagnose') + $scope)).items
    Assert-Probe ($items.Count -eq 3 -and ($items | Where-Object memory_id -eq $memory).version -eq 2) 'diagnosis'
    Assert-Probe (($items | Where-Object memory_id -eq $restricted).reasons -contains 'restricted') 'restricted diagnosis'
    $hits = (Invoke-Memory (@('search','缓存') + $scope)).memories
    Assert-Probe ($hits.Count -eq 1 -and $hits[0].memory_id -ceq $memory -and $hits[0].version -eq 2) 'search v2'
    $sealed = (Invoke-Memory (@('search','sealedorchard') + $scope)).memories
    Assert-Probe ($sealed.Count -eq 0) 'sealed content excluded'

    $stage = 'task recall'
    $config = @{schema_version=1;projects=@(@{cwd=$workspace;project='orchard'});global=@()}
    Write-Fixture "$state/recall.json" ($config | ConvertTo-Json -Depth 4 -Compress)
    $recall = Invoke-Memory @('recall','--cwd',$workspace,'--query-stdin')
    Assert-Probe ($recall.status -eq 'ok' -and $recall.items.Count -eq 1 -and
        $recall.items[0].memory_id -ceq $memory -and $recall.items[0].version -eq 2 -and
        $recall.items[0].scope -eq 'project' -and $recall.items[0].body -ceq $revision) 'v2 task context'
    $other = Invoke-Memory @('recall','--cwd',$guestHome,'--query-stdin')
    Assert-Probe ($other.status -eq 'unmapped' -and $other.items.Count -eq 0) 'unmapped isolation'

    $stage = 'curation'
    $view = (Invoke-Memory (@('agent','curate') + $scope)).curation
    Assert-Probe ($view.mapped -and $view.items.Count -eq 2 -and
        $view.items.memory_id -notcontains $restricted) 'ordinary heads only'
    foreach ($edit in @('7', "pin:${memory}@2", "unpin:${memory}@2", 'off')) {
        $change = @('agent','policy','--expected',$view.policy_token,'--edit',$edit) + $scope
        Assert-Probe ((Invoke-Memory $change).saved) "policy edit $edit"
        $view = (Invoke-Memory (@('agent','curate') + $scope)).curation
        $item = $view.items | Where-Object memory_id -eq $memory
        Assert-Probe ($view.mapped -and $item.version -eq 2 -and
            $item.pinned -eq ($edit -like 'pin:*') -and
            $view.feedback_ranking -eq ($edit -ne 'off')) 'versioned policy'
    }

    # A separate empty Claude root isolates publication from all three sources.
    $stage = 'preview'
    $outputRoot = (Invoke-Memory (@('root','add','--harness','claude','--path',$target) + $scope)).root
    $binding = (Invoke-Memory @('projection','bind',$memory,'--root',$outputRoot.id,'--path','shared.md')).binding
    $plan = (Invoke-Memory @('projection','plan',$binding.binding_id)).plan
    $diff = (Invoke-Memory @('projection','diff',$plan.plan_id)).diff
    Assert-Probe ($plan.action -eq 'create' -and $plan.version -eq 2 -and $plan.root_id -ceq $outputRoot.id -and
        $plan.path -ceq 'shared.md' -and $null -eq $diff.before -and $diff.after -ceq $revision) 'create preview'
    $file = "$target/shared.md"
    $null = Invoke-Guest @('/usr/bin/test','!','-e',$file)
    $stage = 'apply'
    $receipt = (Invoke-Memory @('apply',$plan.plan_id,'--require-exportable')).receipt
    Assert-Probe ($receipt.changed -and (Invoke-Guest @('/usr/bin/cat','--',$file)) -ceq $revision) 'published bytes'
    $stage = 'undo'
    $reverse = (Invoke-Memory @('undo',$receipt.operation_id)).plan
    $undoDiff = (Invoke-Memory @('projection','diff',$reverse.plan_id)).diff
    Assert-Probe ($reverse.action -eq 'remove' -and $reverse.undo_of -ceq $receipt.operation_id -and
        $undoDiff.before -ceq $revision -and $null -eq $undoDiff.after) 'undo preview'
    $undo = (Invoke-Memory @('apply',$reverse.plan_id,'--require-exportable')).receipt
    Assert-Probe $undo.changed 'undo receipt'
    $null = Invoke-Guest @('/usr/bin/test','!','-e',$file)
    Assert-Probe ((Invoke-Guest @('/usr/bin/cat','--',"$claude/shared.md")) -ceq "pear source`n") 'Claude source intact'
} finally {
    [Array]::Clear($key, 0, $key.Length)
    $stage = 'cleanup'
    $null = Invoke-Guest @('/usr/bin/rm','-rf','--',$lab)
}

[ordered]@{
    schema_version = 1
    synthetic = $true
    transport = 'windows-to-wsl'
    candidates = $inventory.candidates.Count
    approved = $paths.Keys
    stable_ids = $true
    dsh_versions = @(1,2)
    codex = 'keep-private'
    search = 'v2'
    recall = @('v2','unmapped')
    curation = @('7','pin-v2','unpin-v2','off')
    projection = @('preview','apply','undo')
    passed = $true
} | ConvertTo-Json -Depth 3

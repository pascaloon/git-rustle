param(
    [string]$Candidate = "$PSScriptRoot/../target/release/git-rustle.exe",
    [ValidateSet('workspace-landing','workspace-resume','workspace-switch','workspace-switch-busy','workspace-manage','workspace-expanded','workspace-header-pin','workspace-header-unpinned','workspace-focus','workspace-groups','workspace-grouped','workspace-group-picker')]
    [string[]]$Scenarios = @('workspace-switch','workspace-manage','workspace-expanded'),
    [Parameter(Mandatory)][string]$OutputDirectory,
    [ValidateRange(1,100)][int]$Samples = 15,
    [ValidateRange(10,120)][int]$TimeoutSeconds = 30,
    [ValidateSet('1440x900','900x600')][string]$WindowSize = '1440x900',
    [ValidateSet('dark','light')][string]$Theme = 'dark',
    [switch]$DisableDirectComposition,
    [switch]$Screenshots
)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/benchmark-screenshot.ps1"
. "$PSScriptRoot/benchmark-processes.ps1"
$Candidate = (Resolve-Path -LiteralPath $Candidate).Path
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
New-Item -ItemType Directory -Path $OutputDirectory | Out-Null
$tempRoot = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\','/')
$welcome = Join-Path $tempRoot ('git-rustle-workspaces-' + [guid]::NewGuid().ToString('N'))
$marker = Join-Path $welcome 'disposable-workspace-fixture'
$gitEnv = @(Get-ChildItem Env: | Where-Object Name -like 'GIT_*' | ForEach-Object Name)
$names = @($gitEnv + @('LOCALAPPDATA','APPDATA','GPUI_DISABLE_DIRECT_COMPOSITION','GIT_CONFIG_GLOBAL','GIT_CONFIG_NOSYSTEM','GIT_TERMINAL_PROMPT','GIT_COMMITTER_DATE',
    'GIT_RUSTLE_TIMING','GIT_RUSTLE_TRACE','GIT_RUSTLE_AUTOQUIT','GIT_RUSTLE_SCENARIO','GIT_RUSTLE_BENCH_WINDOW') | Select-Object -Unique)
$saved = @{}
foreach ($name in $names) { $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }

function Invoke-FixtureGit([string]$Path, [string[]]$Arguments) {
    $output = @(& git -C $Path @Arguments 2>&1)
    if ($LASTEXITCODE -ne 0) { throw "Fixture Git failed: $($Arguments -join ' '): $($output -join ' ')" }
    $output -join "`n"
}

function Get-FixtureState([string]$Path) {
    [ordered]@{
        head = (Invoke-FixtureGit $Path @('rev-parse','HEAD'))
        branch = (Invoke-FixtureGit $Path @('symbolic-ref','HEAD'))
        refs = (Invoke-FixtureGit $Path @('show-ref'))
        status = (Invoke-FixtureGit $Path @('status','--porcelain=v1'))
        index = (Invoke-FixtureGit $Path @('ls-files','--stage'))
        stashes = (Invoke-FixtureGit $Path @('stash','list','--format=%H'))
        files = @(Get-ChildItem -LiteralPath $Path -File | Sort-Object Name | ForEach-Object {
            @{ name = $_.Name; hash = (Get-FileHash -LiteralPath $_.FullName).Hash }
        })
    } | ConvertTo-Json -Depth 4 -Compress
}

function Read-Mark([string]$Log, [string]$Label) {
    $match = [regex]::Match($Log, "(?m)^$Label ([\d.]+) ms\r?$")
    if (!$match.Success) { throw "Missing timing $Label" }
    [double]::Parse($match.Groups[1].Value, [cultureinfo]::InvariantCulture)
}

try {
    New-Item -ItemType Directory -Path $welcome | Out-Null
    [IO.File]::WriteAllText($marker, 'disposable workspace fixture')
    foreach ($name in $gitEnv) { Remove-Item -LiteralPath "Env:$name" }
    $env:GIT_CONFIG_NOSYSTEM = '1'
    $env:GIT_CONFIG_GLOBAL = Join-Path $OutputDirectory 'empty-gitconfig'
    [IO.File]::WriteAllText($env:GIT_CONFIG_GLOBAL, '')
    $env:GIT_TERMINAL_PROMPT = '0'
    $env:GIT_RUSTLE_TIMING = '1'
    $env:GIT_RUSTLE_TRACE = if ($Screenshots) { '1' } else { $null }
    $env:GIT_RUSTLE_AUTOQUIT = if ($Screenshots) { '600000' } else { '10' }
    $env:GIT_RUSTLE_BENCH_WINDOW = $WindowSize
    $env:GPUI_DISABLE_DIRECT_COMPOSITION = if ($DisableDirectComposition) { '1' } else { $null }

    $first = Join-Path $OutputDirectory 'fixtures/Client work/website'
    $second = Join-Path $OutputDirectory 'fixtures/Release review/website'
    $missing = Join-Path $OutputDirectory 'fixtures/Moved checkout/website'
    New-Item -ItemType Directory -Path $first, (Split-Path -Parent $second) | Out-Null
    Invoke-FixtureGit $first @('init','-b','main') | Out-Null
    Invoke-FixtureGit $first @('config','core.hooksPath','disabled-fixture-hooks') | Out-Null
    Invoke-FixtureGit $first @('config','core.autocrlf','false') | Out-Null
    foreach ($i in 1..100) {
        $date = ([DateTimeOffset]'2026-01-01T12:00:00Z').AddMinutes($i).ToString('o')
        [IO.File]::WriteAllText((Join-Path $first 'README.md'), "Workspace fixture revision $i`n")
        Invoke-FixtureGit $first @('add','README.md') | Out-Null
        $env:GIT_COMMITTER_DATE = $date
        Invoke-FixtureGit $first @('-c','user.name=Workspace Fixture','-c','user.email=fixture@example.invalid','-c','commit.gpgsign=false','commit','--date',$date,'-m',"Workspace fixture revision $i") | Out-Null
    }
    Remove-Item Env:GIT_COMMITTER_DATE
    Invoke-FixtureGit $first @('clone','--local',$first,$second) | Out-Null
    Invoke-FixtureGit $second @('remote','remove','origin') | Out-Null
    [IO.File]::AppendAllText((Join-Path $first 'README.md'), "Stashed workspace edit`n")
    Invoke-FixtureGit $first @('-c','user.name=Workspace Fixture','-c','user.email=fixture@example.invalid','stash','push','-m','Workspace fixture stash') | Out-Null
    [IO.File]::WriteAllText((Join-Path $first 'README.md'), "Staged workspace edit`n")
    Invoke-FixtureGit $first @('add','README.md') | Out-Null
    [IO.File]::AppendAllText((Join-Path $first 'README.md'), "Unstaged workspace edit`n")
    [IO.File]::WriteAllText((Join-Path $first 'notes.txt'), "Untracked workspace note`n")
    $beforeFirst = Get-FixtureState $first
    $beforeSecond = Get-FixtureState $second
    $beforeFirst | Set-Content -LiteralPath (Join-Path $OutputDirectory 'first-before.json')
    $beforeSecond | Set-Content -LiteralPath (Join-Path $OutputDirectory 'second-before.json')

    $seed = @{ next_id = 3; groups = @(
        @{id=0; name='Default'; repositories=@()},
        @{id=1; name='Client projects'; repositories=@($first,$second,$missing)},
        @{id=2; name='Personal'; repositories=@($second)}
    ) } | ConvertTo-Json -Depth 4
    $groupedSeed = @{ next_group = 2; repositories = @(); groups = @(
        @{id=0; name='Client work'; repositories=@($first)},
        @{id=1; name='Release review'; repositories=@($second,$missing)}
    ) } | ConvertTo-Json -Depth 4
    $results = foreach ($scenario in $Scenarios) {
        $env:GIT_RUSTLE_SCENARIO = $scenario
        $measured = if ($Screenshots -or $scenario -in @('workspace-landing','workspace-manage','workspace-groups','workspace-group-picker')) { @(0) } else { -1..($Samples-1) }
        foreach ($sample in $measured) {
            $directory = Join-Path $OutputDirectory "$scenario/$sample"
            $env:LOCALAPPDATA = Join-Path $directory 'appdata'
            $env:APPDATA = Join-Path $directory 'roaming'
            $settings = Join-Path $env:LOCALAPPDATA 'git-rustle'
            New-Item -ItemType Directory -Path $settings, $env:APPDATA | Out-Null
            $scenarioSeed = if ($scenario -in @('workspace-grouped','workspace-group-picker')) { $groupedSeed } else { $seed }
            $scenarioSeed | Set-Content -LiteralPath (Join-Path $settings 'workspaces.json')
            [IO.File]::WriteAllText((Join-Path $settings 'workspaces.fixture'), 'disposable workspace fixture')
            @{ theme = $Theme } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $settings 'appearance.json')
            ConvertTo-Json -InputObject @($first,$second) | Set-Content -LiteralPath (Join-Path $settings 'recent-repositories.json')
            $log = Join-Path $directory 'app.log'
            if (!$Screenshots) { Assert-BenchmarkIdle -WorkspaceRoot (Resolve-Path "$PSScriptRoot/..").Path -AuditPath (Join-Path $OutputDirectory 'background-processes.json') }
            $app = Start-BenchmarkNativeProcess -FilePath $Candidate -ArgumentList @(('"' + $welcome + '"'),'--no-cache') -RedirectStandardError $log
            try {
                if ($Screenshots) {
                    $deadline = [Diagnostics.Stopwatch]::StartNew()
                    do {
                        if ($app.WaitForExit(0) -or $deadline.Elapsed.TotalSeconds -ge $TimeoutSeconds) { throw "Missing workspace paint: $log" }
                        $ready = Get-Content -LiteralPath $log -ErrorAction SilentlyContinue | Where-Object { $_ -match 'desktop scenario frame' } | Select-Object -Last 1
                        if (!$ready) { Start-Sleep -Milliseconds 40 }
                    } until ($ready)
                    @{ scenario = $scenario; paintMark = $ready } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $directory 'readiness.json')
                    Save-BenchmarkNativeScreenshot -Process $app -OutputPath (Join-Path $directory 'screenshot.png') -CloseAfterCapture | Out-Null
                }
                if (!$app.WaitForExit($TimeoutSeconds * 1000) -or $app.ExitCode -ne 0) { throw "Workspace scenario failed: $log" }
            } finally { $app.Dispose() }
            $trace = Get-Content -LiteralPath $log -Raw
            if ($trace -notmatch 'desktop scenario frame') { throw "Missing verified workspace paint: $log" }
            if ($scenario -eq 'workspace-manage') {
                $stored = Get-Content -LiteralPath (Join-Path $settings 'workspaces.json') -Raw | ConvertFrom-Json
                $expected = @($second,$missing,$first)
                if ($stored.groups -or $stored.repositories.Count -ne 3) { throw 'Pins were not saved as a single list' }
                for ($i=0; $i -lt $expected.Count; $i++) {
                    $savedPath = $stored.repositories[$i].Replace('\\?\','')
                    if ($savedPath -ine $expected[$i]) { throw "Unexpected saved pin: $savedPath" }
                }
            }
            if ($scenario -eq 'workspace-groups') {
                $stored = Get-Content -LiteralPath (Join-Path $settings 'workspaces.json') -Raw | ConvertFrom-Json
                if ($stored.groups.Count -ne 2 -or $stored.repositories.Count -ne 1 -or $stored.repositories[0] -ine $missing) { throw 'Wrong grouped pin counts' }
                for ($i=0; $i -lt 2; $i++) {
                    $expectedName = @('Client work','Release review')[$i]
                    $expectedPath = @($first,$second)[$i]
                    $group = $stored.groups[$i]
                    if ($group.name -cne $expectedName -or $group.repositories.Count -ne 1 -or $group.repositories[0].Replace('\\?\','') -ine $expectedPath) { throw "Wrong saved group $expectedName" }
                }
            }
            if ($sample -ge 0 -and $scenario -ne 'workspace-landing') {
                [pscustomobject]@{
                    scenario = $scenario; sample = $sample
                    landingOpenMs = (Read-Mark $trace 'workspace landing open')
                    pinSwitchMs = if ($scenario -ne 'workspace-switch-busy') { Read-Mark $trace 'workspace pin switch' }
                    recentSwitchMs = if ($scenario -eq 'workspace-switch-busy') { Read-Mark $trace 'workspace recent switch' }
                    expandMs = if ($scenario -in @('workspace-expanded','workspace-manage','workspace-groups','workspace-grouped')) { Read-Mark $trace 'workspace hover expand' }
                    collapseMs = if ($scenario -eq 'workspace-manage') { Read-Mark $trace 'workspace hover collapse' }
                    headerPinMs = if ($scenario -in @('workspace-header-pin','workspace-header-unpinned')) { Read-Mark $trace 'repository pin reveal' }
                }
            }
        }
    }
    $afterFirst = Get-FixtureState $first
    $afterSecond = Get-FixtureState $second
    $afterFirst | Set-Content -LiteralPath (Join-Path $OutputDirectory 'first-after.json')
    $afterSecond | Set-Content -LiteralPath (Join-Path $OutputDirectory 'second-after.json')
    if ($beforeFirst -cne $afterFirst -or $beforeSecond -cne $afterSecond) { throw 'Workspace scenarios changed a Git fixture' }
    if (!$Screenshots) {
        ConvertTo-Json -InputObject @($results) | Set-Content -LiteralPath (Join-Path $OutputDirectory 'samples.json')
        $summary = foreach ($group in ($results | Group-Object scenario)) {
            $open = @($group.Group.landingOpenMs | Sort-Object)
            $switch = @(if ($group.Name -eq 'workspace-switch-busy') { $group.Group.recentSwitchMs | Sort-Object } else { $group.Group.pinSwitchMs | Sort-Object })
            $expand = @($group.Group.expandMs | Where-Object { $null -ne $_ } | Sort-Object)
            $pin = @($group.Group.headerPinMs | Where-Object { $null -ne $_ } | Sort-Object)
            $median = [Math]::Ceiling($group.Count * 0.5) - 1
            $p95 = [Math]::Ceiling($group.Count * 0.95) - 1
            [pscustomobject]@{ scenario=$group.Name; samples=$group.Count; landingMedianMs=$open[$median]; landingP95Ms=$open[$p95]; switchMedianMs=$switch[$median]; switchP95Ms=$switch[$p95]; expandMedianMs=$expand[$median]; expandP95Ms=$expand[$p95]; headerPinMedianMs=$pin[$median]; headerPinP95Ms=$pin[$p95] }
        }
        ConvertTo-Json -InputObject @($summary) | Set-Content -LiteralPath (Join-Path $OutputDirectory 'summary.json')
        $summary | Format-Table -AutoSize
    }
} finally {
    foreach ($name in $names) { [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process') }
    if ([IO.Path]::GetDirectoryName($welcome) -ceq $tempRoot -and
        [IO.Path]::GetFileName($welcome) -match '^git-rustle-workspaces-[0-9a-f]{32}$' -and
        [IO.File]::Exists($marker) -and [IO.File]::ReadAllText($marker) -ceq 'disposable workspace fixture') {
        Remove-Item -LiteralPath $marker
        Remove-Item -LiteralPath $welcome
    }
}

param(
    [string]$Candidate="$PSScriptRoot/../target/release/git-rustle.exe",
    [string[]]$Scenarios=@('graph-multiselect','graph-selection-boundary','ghost-files-github','ghost-files-gitlab','multi-details','pending-graph','stash-preview','stash-file','stash-pop','dense-labels','checkout-simple','detached-commit','diff-base','diff-base-choose','graph-polish','graph-polish-detached','graph-commit-menu','graph-request-menu','graph-request-compose','graph-new-branch','graph-new-branch-review','graph-reset','graph-reset-review','graph-delete','graph-delete-review','graph-branch-menu','graph-commit-menu-edge','graph-branch-menu-edge','cherry-pick-one','cherry-pick-many','cherry-pick-review'),
    [ValidateRange(1,100)][int]$Samples=15,
    [switch]$Screenshots,
    [switch]$LightTheme,
    [ValidateSet('dark','light')][string]$Theme = 'dark',
    [switch]$DisableDirectComposition,
    [ValidateSet('1440x900','900x600')][string]$WindowSize = '1440x900',
    [string]$IdleWorkspaceRoot="$PSScriptRoot/..",
    [Parameter(Mandatory)][string]$OutputDirectory
)
$ErrorActionPreference='Stop'
if ($LightTheme) { $Theme = 'light' }
. "$PSScriptRoot/benchmark-screenshot.ps1"
. "$PSScriptRoot/benchmark-processes.ps1"
$Candidate=(Resolve-Path -LiteralPath $Candidate).Path
$OutputDirectory=[IO.Path]::GetFullPath($OutputDirectory)
if(Test-Path -LiteralPath $OutputDirectory){throw 'Retaining existing graph-feature run'}
New-Item -ItemType Directory -Path $OutputDirectory|Out-Null
$saved=@{};$names=@('LOCALAPPDATA','APPDATA','GIT_CONFIG_GLOBAL','GIT_CONFIG_NOSYSTEM','GIT_TERMINAL_PROMPT','GIT_AUTHOR_DATE','GIT_COMMITTER_DATE','GIT_RUSTLE_TIMING','GIT_RUSTLE_TRACE','GIT_RUSTLE_AUTOQUIT','GIT_RUSTLE_SCENARIO','GIT_RUSTLE_DUMP','GIT_RUSTLE_BASE_CHOOSER_CAPTURE','GPUI_DISABLE_DIRECT_COMPOSITION')
foreach($name in $names){$saved[$name]=[Environment]::GetEnvironmentVariable($name,'Process')}
$results=[Collections.Generic.List[object]]::new()
function Graph-Git([string]$Path,[string[]]$Arguments){$value=@(& git -C $Path @Arguments 2>&1);if($LASTEXITCODE-ne0){throw "Fixture Git failed: $($value-join' ')"};return ($value-join"`n")}
function Read-GraphLiveLog([string]$Path){
    $stream=$null;$reader=$null
    try{
        $stream=[IO.File]::Open($Path,[IO.FileMode]::Open,[IO.FileAccess]::Read,([IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete))
        $reader=[IO.StreamReader]::new($stream,[Text.Encoding]::UTF8,$true)
        return $reader.ReadToEnd()
    }catch [IO.IOException]{return ''}
    finally{if($null-ne$reader){$reader.Dispose()}elseif($null-ne$stream){$stream.Dispose()}}
}
function Graph-State([string]$Path){return @{head=Graph-Git $Path @('rev-parse','HEAD');branch=Graph-Git $Path @('branch','--show-current');refs=Graph-Git $Path @('for-each-ref','--format=%(objectname) %(refname)','refs/heads','refs/remotes','refs/tags');stashes=Graph-Git $Path @('stash','list','--format=%H %s');status=Graph-Git $Path @('status','--porcelain=v1');index=Graph-Git $Path @('write-tree');files=@(Get-ChildItem -LiteralPath $Path -File|ForEach-Object{@{name=$_.Name;sha=(Get-FileHash -LiteralPath $_.FullName).Hash}})}|ConvertTo-Json -Depth 5 -Compress}
function New-SelectionBoundaryFixture([string]$Fixture){
    $previousAuthorDate=$env:GIT_AUTHOR_DATE;$previousCommitterDate=$env:GIT_COMMITTER_DATE
    try{
    Set-Content -LiteralPath (Join-Path $Fixture '.git/git-rustle-graph-fixture') -Value 'disposable graph feature fixture'
    $oids=@{}
    Set-Content -LiteralPath (Join-Path $Fixture 'file.txt') -Value 'Read-only lane reuse fixture'
    Graph-Git $Fixture @('add','.')|Out-Null
    $env:GIT_AUTHOR_DATE=$env:GIT_COMMITTER_DATE='2001-01-01T00:00:00Z'
    Graph-Git $Fixture @('commit','-m','Older protected history')|Out-Null
    $oids[0]=Graph-Git $Fixture @('rev-parse','HEAD')
    $tree=Graph-Git $Fixture @('rev-parse','HEAD^{tree}')
    foreach($entry in @(@(1,0,'Protected base'),@(2,1,'Parallel side ancestor'),@(4,2,'Parallel side tip'),@(6,1,'Unrelated branch convergence'),@(7,6,'Ended branch ancestor'),@(8,7,'Ended branch tip'),@(9,6,'Main parallel tip'),@(3,1,'Topic ancestor'),@(5,3,'Selected topic'),@(10,5,'Newer topic commit'))){
        $n=[int]$entry[0];$parent=[int]$entry[1]
        $env:GIT_AUTHOR_DATE=$env:GIT_COMMITTER_DATE=('2001-01-01T00:00:{0:d2}Z'-f$n)
        $parents=@('-p',$oids[$parent])
        if($n -eq 5){$parents+=@('-p',$oids[4])}
        $oids[$n]=Graph-Git $Fixture (@('commit-tree',$tree)+$parents+@('-m',$entry[2]))
    }
    Graph-Git $Fixture @('update-ref','refs/heads/main',$oids[9])|Out-Null
    Graph-Git $Fixture @('branch','newer-topic',$oids[10])|Out-Null
    Graph-Git $Fixture @('branch','ended-topic',$oids[8])|Out-Null
    Graph-Git $Fixture @('branch','selected-topic',$oids[5])|Out-Null
    Graph-Git $Fixture @('branch','parallel-side',$oids[4])|Out-Null
    Graph-Git $Fixture @('reset','--hard','main')|Out-Null
    }finally{$env:GIT_AUTHOR_DATE=$previousAuthorDate;$env:GIT_COMMITTER_DATE=$previousCommitterDate}
}
try{
    $previousBenchWindow=$env:GIT_RUSTLE_BENCH_WINDOW
    $env:GIT_RUSTLE_BENCH_WINDOW=$WindowSize
    if($DisableDirectComposition){$env:GPUI_DISABLE_DIRECT_COMPOSITION='1'}
    $env:GIT_CONFIG_GLOBAL='NUL';$env:GIT_CONFIG_NOSYSTEM='1';$env:GIT_TERMINAL_PROMPT='0';$env:GIT_RUSTLE_TIMING='1';$env:GIT_RUSTLE_TRACE='1'
    $env:GIT_AUTHOR_DATE='2026-01-01T12:00:00+0000';$env:GIT_COMMITTER_DATE=$env:GIT_AUTHOR_DATE
    foreach($scenario in $Scenarios){
        if($scenario-notin@('graph-multiselect','graph-selection-boundary','ghost-files-github','ghost-files-gitlab','multi-details','pending-graph','stash-preview','stash-file','stash-pop','dense-labels','checkout-simple','detached-commit','diff-base','diff-base-choose','graph-polish','graph-polish-detached','graph-commit-menu','graph-request-menu','graph-request-compose','graph-new-branch','graph-new-branch-review','graph-reset','graph-reset-review','graph-delete','graph-delete-review','graph-branch-menu','graph-commit-menu-edge','graph-branch-menu-edge','cherry-pick-one','cherry-pick-many','cherry-pick-review')){throw "Unknown graph feature $scenario"}
        $samplesForScenario=if($Screenshots){@(0)}else{@(-1..($Samples-1))}
        foreach($sample in $samplesForScenario){
            if(!$Screenshots){Assert-BenchmarkIdle -WorkspaceRoot (Resolve-Path $IdleWorkspaceRoot).Path -AuditPath (Join-Path $OutputDirectory 'background-processes.json')}
            $env:GIT_AUTHOR_DATE=$env:GIT_COMMITTER_DATE='2026-01-01T12:00:00+0000'
            $directory=Join-Path $OutputDirectory "$scenario-$sample";New-Item -ItemType Directory -Path $directory|Out-Null
            $fixture=Join-Path $directory 'repository';New-Item -ItemType Directory -Path $fixture|Out-Null
            $env:LOCALAPPDATA=Join-Path $directory 'app-data';$env:APPDATA=$env:LOCALAPPDATA;New-Item -ItemType Directory -Path $env:LOCALAPPDATA|Out-Null
            $appearanceDir=Join-Path $env:LOCALAPPDATA 'git-rustle';New-Item -ItemType Directory -Path $appearanceDir -Force|Out-Null
            @{theme=$Theme;light_theme=($Theme -eq 'light')}|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $appearanceDir 'appearance.json')
            Graph-Git $fixture @('init','-b','main')|Out-Null
            foreach($config in @(@('user.name','Graph Fixture'),@('user.email','graph@example.test'),@('commit.gpgSign','false'),@('core.hooksPath','disabled-fixture-hooks'),@('core.autocrlf','false'))){Graph-Git $fixture @('config',$config[0],$config[1])|Out-Null}
            if($scenario-eq'graph-selection-boundary'){New-SelectionBoundaryFixture $fixture}else{
            Set-Content -LiteralPath (Join-Path $fixture '.git/git-rustle-graph-fixture') -Value 'disposable graph feature fixture'
            foreach($n in 0..3){Set-Content -LiteralPath (Join-Path $fixture 'file.txt') -Value "base $n";Graph-Git $fixture @('add','.')|Out-Null;Graph-Git $fixture @('commit','-m',"Base commit $n with a useful long subject for graph layout validation")|Out-Null}
            Graph-Git $fixture @('checkout','-b','topic')|Out-Null
            foreach($n in 0..1){Set-Content -LiteralPath (Join-Path $fixture 'file.txt') -Value "topic $n";Graph-Git $fixture @('commit','-am',"Topic commit $n")|Out-Null}
            Graph-Git $fixture @('checkout','main')|Out-Null;Set-Content -LiteralPath (Join-Path $fixture 'main.txt') -Value 'main advanced';Graph-Git $fixture @('add','.')|Out-Null;Graph-Git $fixture @('commit','-m','Main advanced after topic diverged')|Out-Null
            if($scenario-eq'graph-branch-menu-edge'){
                foreach($n in 0..15){Graph-Git $fixture @('update-ref',("refs/heads/long-menu-{0:d2}" -f $n),'topic')|Out-Null}
            }
            if($scenario-like'graph-polish*'){
                Graph-Git $fixture @('merge','--no-ff','topic','-m','Merge dense graph fixture')|Out-Null
                # Automation often publishes sibling merges sharing both parents.
                # Each is a separate lane tip, even below another visible commit.
                foreach($n in 1..2){
                    $env:GIT_AUTHOR_DATE=$env:GIT_COMMITTER_DATE="2026-01-01T12:00:0${n}+0000"
                    $tip=Graph-Git $fixture @('commit-tree','HEAD^{tree}','-p','HEAD^1','-p','HEAD^2','-m',"Parallel merge $n")
                    Graph-Git $fixture @('update-ref',"refs/remotes/origin/automation/$n",$tip)|Out-Null
                }
                Graph-Git $fixture @('update-ref','refs/remotes/origin/fetched','HEAD')|Out-Null
                Graph-Git $fixture @('config','branch.main.remote','origin')|Out-Null
                Graph-Git $fixture @('config','branch.main.merge','refs/heads/server-only')|Out-Null
                if($scenario-eq'graph-polish-detached'){Graph-Git $fixture @('checkout','--detach','main')|Out-Null}
                Set-Content -LiteralPath (Join-Path $fixture 'pending.txt') -Value 'Pending graph polish fixture'
            }
            if($scenario-eq'detached-commit'){
                Graph-Git $fixture @('checkout','--detach','main~1')|Out-Null
                Set-Content -LiteralPath (Join-Path $fixture 'file.txt') -Value 'detached pending change'
                $env:GIT_AUTHOR_DATE=$env:GIT_COMMITTER_DATE='2026-01-02T12:00:00+0000'
            }
            if($scenario-eq'pending-graph'){
                Graph-Git $fixture @('update-ref','refs/remotes/origin/main','HEAD')|Out-Null
                Graph-Git $fixture @('reset','--hard','HEAD~1')|Out-Null
                Set-Content -LiteralPath (Join-Path $fixture 'pending.txt') -Value 'Pending beside incoming remote history'
            }
            if($scenario-like'graph-new-branch*'){
                Set-Content -LiteralPath (Join-Path $fixture 'file.txt') -Value 'staged branch work'
                Graph-Git $fixture @('add','file.txt')|Out-Null
                Set-Content -LiteralPath (Join-Path $fixture 'file.txt') -Value 'unstaged branch work'
                Set-Content -LiteralPath (Join-Path $fixture 'untracked.txt') -Value 'untracked branch work'
            }
            if($scenario-like'stash-*'){
                foreach($stashNumber in 1..3){
                    Set-Content -LiteralPath (Join-Path $fixture 'file.txt') -Value "saved tracked change $stashNumber"
                    Set-Content -LiteralPath (Join-Path $fixture 'saved-untracked.txt') -Value "saved untracked change $stashNumber"
                    Graph-Git $fixture @('stash','push','-u','-m',"Saved work $stashNumber")|Out-Null
                }
            }
            }
            $before=Graph-State $fixture;$before|Set-Content -LiteralPath (Join-Path $directory 'before.json')
            $env:GIT_RUSTLE_BASE_CHOOSER_CAPTURE=if($Screenshots -and $scenario -eq 'diff-base-choose'){'1'}else{'0'}
            $env:GIT_RUSTLE_SCENARIO=$scenario;$env:GIT_RUSTLE_AUTOQUIT=if($Screenshots){'600000'}else{'100'};$env:GIT_RUSTLE_DUMP=Join-Path $directory 'state.txt'
            $log=Join-Path $directory 'app.log';$process=$null
            try{
                $process=Start-BenchmarkNativeProcess -FilePath $Candidate -ArgumentList @(('"'+$fixture+'"'),'--no-cache') -RedirectStandardError $log
                if($Screenshots){
                    $deadline=[DateTime]::UtcNow.AddSeconds(45)
                    $ready=$false
                    while([DateTime]::UtcNow-lt$deadline){
                        if($process.WaitForExit(0)){throw "Scenario exited before screenshot: $log"}
                        $observed=Read-GraphLiveLog $log
                        if($observed-match'(graph feature|graph context|graph polish) verified frame'){$ready=$true;break}
                        Start-Sleep -Milliseconds 50
                    }
                    if(!$ready){throw "Graph scenario paint timeout: $log"}
                    Save-BenchmarkNativeScreenshot -Process $process -OutputPath (Join-Path $directory 'screenshot.png') -CloseAfterCapture -TimeoutSeconds 15|Out-Null
                }
                if(!$process.WaitForExit(60000)){throw "Graph scenario timeout: $log"};if($process.ExitCode-ne0){throw "Graph scenario failed: $log"}
            }finally{if($null-ne$process){$process.Dispose()}}
            $text=Read-GraphLiveLog $log
            if($text-notmatch'(graph feature|graph context|graph polish) verified frame'){throw "Missing verified paint: $log"}
            $start=[regex]::Match($text,'([0-9.]+) ms\s+(?:graph feature|graph context|graph polish) requested');$end=[regex]::Match($text,'([0-9.]+) ms\s+(?:graph feature|graph context|graph polish) verified frame')
            $after=Graph-State $fixture;$after|Set-Content -LiteralPath (Join-Path $directory 'after.json')
            $a=$after|ConvertFrom-Json;$b=$before|ConvertFrom-Json
            foreach($key in @('refs')){if($a.$key-cne$b.$key){throw "Graph feature changed unrelated $key"}}
            if($scenario-notin@('stash-pop','detached-commit')-and($a.status-cne$b.status-or$a.stashes-cne$b.stashes)){throw 'Graph feature changed unrelated status or stashes'}
            if($scenario-eq'checkout-simple'){
                if($a.branch-cne'topic'){throw 'Checkout failed to attach topic'}
                if($a.index-cne(Graph-Git $fixture @('rev-parse','HEAD^{tree}'))){throw 'Checkout index differs from target tree'}
            }elseif($scenario-eq'detached-commit'){
                if($a.branch-cne''-or$a.head-ceq$b.head){throw 'Detached commit did not advance detached HEAD'}
                if((Graph-Git $fixture @('rev-parse','HEAD^'))-cne$b.head){throw 'Detached commit has wrong parent'}
                if($a.status-cne''-or$a.stashes-cne$b.stashes){throw 'Detached commit did not preserve expected repository state'}
                if($a.index-cne(Graph-Git $fixture @('rev-parse','HEAD^{tree}'))){throw 'Detached commit index differs from committed tree'}
                if((Graph-Git $fixture @('show','HEAD:file.txt')).Trim()-cne'detached pending change'){throw 'Detached commit lost pending content'}
            }elseif($scenario-eq'stash-pop'){
                if($a.index-cne$b.index-or$a.head-cne$b.head-or$a.branch-cne$b.branch){throw 'Stash Pop changed HEAD or index'}
                if((Graph-Git $fixture @('stash','list','--format=%s'))-match'Saved work 3'){throw 'Successful Pop did not drop selected stash'}
                if((Get-Content -LiteralPath (Join-Path $fixture 'file.txt') -Raw).Trim()-cne'saved tracked change 3'){throw 'Stash Pop tracked content differs'}
                if((Get-Content -LiteralPath (Join-Path $fixture 'saved-untracked.txt') -Raw).Trim()-cne'saved untracked change 3'){throw 'Stash Pop untracked content differs'}
                if(@(& git -C $fixture stash list).Count-ne2){throw 'Stash Pop removed an unrelated stash'}
            }else{
                if($a.index-cne$b.index-or($a.files|ConvertTo-Json -Compress)-cne($b.files|ConvertTo-Json -Compress)){throw 'Read-only graph feature changed index or worktree'}
                if($a.head-cne$b.head-or$a.branch-cne$b.branch){throw 'Read-only graph scenario changed HEAD'}
            }
            $result=[ordered]@{scenario=$scenario;sample=$sample;warmup=($sample-eq-1);ms=([double]$end.Groups[1].Value-[double]$start.Groups[1].Value);screenshot=[bool]$Screenshots}
            if($scenario -in @('cherry-pick-one','cherry-pick-many')){
                $confirmed=[regex]::Match($text,'([0-9.]+) ms\s+cherry pick confirmed')
                $applied=[regex]::Match($text,'([0-9.]+) ms\s+cherry pick applied frame')
                if(!$confirmed.Success -or !$applied.Success){throw 'Missing cherry-pick action paint interval'}
                $result.applyFrameMs=[double]$applied.Groups[1].Value-[double]$confirmed.Groups[1].Value
                $result.undoFrameMs=[double]$end.Groups[1].Value-[double]$applied.Groups[1].Value
            }
            $results.Add([pscustomobject]$result)
            $results.ToArray()|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $OutputDirectory 'samples.json')
        }
    }
}finally{
    $env:GIT_RUSTLE_BENCH_WINDOW=$previousBenchWindow
    foreach($name in $names){[Environment]::SetEnvironmentVariable($name,$saved[$name],'Process')}
    @{candidate=$Candidate;sha256=(Get-FileHash -LiteralPath $Candidate).Hash;screenshots=$Screenshots;directCompositionDisabled=[bool]$DisableDirectComposition;limitations='Candidate-only real actions through verified GPUI paint on private desktops. Capture runs are separate from timing. Does not measure physical input, scanout or employer network.'}|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $OutputDirectory 'provenance.json')
}

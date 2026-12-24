<#
.SYNOPSIS
    Rebuild Tai Input Statistics on a newer upstream tag and update the fork branch.
.DESCRIPTION
    Run from a clean checkout of feat/input-stats. The current branch is rebased onto
    refs/tags/<Tag>, then checked and built. Nothing is pushed unless every check passes.
    On a rebase conflict or failed check the working tree is left as-is for inspection.
.EXAMPLE
    .\rust\scripts\sync-input-stats.ps1 -Tag v2.7.1
#>
param(
    [Parameter(Mandatory = $true)][string]$Tag,
    [string]$Remote = 'upstream',
    [string]$Fork = 'origin',
    [string]$Branch = 'feat/input-stats',
    [switch]$SkipPush
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$rust = Join-Path $repo 'rust'
$app = Join-Path $rust 'app'

function Invoke-Native {
    param([Parameter(Mandatory = $true)][string]$File, [string[]]$Args = @(), [string]$Cwd = $repo)
    Push-Location $Cwd
    try {
        & $File @Args
        if ($LASTEXITCODE -ne 0) { throw "$File $($Args -join ' ') failed with exit code $LASTEXITCODE" }
    } finally { Pop-Location }
}

try {
    $dirty = & git -C $repo status --porcelain
    if ($LASTEXITCODE -ne 0) { throw 'Run this script from a Git checkout of the fork.' }
    if ($dirty) { throw 'Working tree is not clean. Commit or stash changes before syncing.' }
    $current = (& git -C $repo branch --show-current).Trim()
    if ($current -ne $Branch) { throw "Expected branch '$Branch', currently on '$current'." }

    Invoke-Native git @('-C', $repo, 'fetch', '--tags', $Remote)
    $resolved = (& git -C $repo rev-parse --verify --quiet "refs/tags/$Tag^{commit}").Trim()
    if ($LASTEXITCODE -ne 0 -or -not $resolved) { throw "Tag '$Tag' was not fetched from '$Remote'." }

    Write-Host "Rebasing $Branch onto $Tag ($resolved) ..."
    & git -C $repo rebase "refs/tags/$Tag"
    if ($LASTEXITCODE -ne 0) {
        Write-Warning 'Rebase stopped. Resolve the listed files, git add + git rebase --continue, then rerun the checks. To give up: git rebase --abort'
        exit 1
    }

    $node = Get-Command node -ErrorAction Stop
    Invoke-Native $node.Source @("$rust/scripts/check-i18n.mjs") $rust
    Invoke-Native $node.Source @('--test', "$rust/scripts/i18n.test.mjs") $rust
    Invoke-Native npm @('ci') $app
    Invoke-Native npm @('run', 'build') $app
    Invoke-Native cargo @('test', '-p', 'tai-core') $rust
    Invoke-Native cargo @('clippy', '--workspace') $rust
    Invoke-Native cargo @('build', '--release', '-p', 'tai-app', '--features', 'tauri/custom-protocol') $rust

    $exe = Join-Path $rust 'target\release\tai-app.exe'
    if (-not (Test-Path -LiteralPath $exe)) { throw "Build succeeded but $exe is missing." }
    Write-Host "Built $exe"
    if (-not $SkipPush) {
        Write-Host 'Rebuild and smoke-test the new executable before publishing the fork branch.'
        Invoke-Native git @('-C', $repo, 'push', '--force-with-lease', $Fork, $Branch)
    }
} catch {
    Write-Error $_
    exit 1
}

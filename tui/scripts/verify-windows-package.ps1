param(
    [Parameter(Mandatory = $true)]
    [string] $Archive
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$archivePath = (Resolve-Path -LiteralPath $Archive).Path
$archiveName = Split-Path -Leaf $archivePath
if ($archiveName -notmatch '^solidtime-tui-v(?<Version>\d+\.\d+\.\d+)-windows-x86_64\.zip$') {
    throw "Unexpected Windows dashboard archive name: $archiveName"
}
$version = $Matches.Version
$checksum, $checksumName = (Get-Content -LiteralPath "$archivePath.sha256" -Raw).Trim() -split '\s+', 2
# Git Bash can prefix the filename with the binary-mode marker from sha256sum.
$checksumName = $checksumName -creplace '^\*', ''
if ($checksumName -cne $archiveName -or (Get-FileHash -Algorithm SHA256 -LiteralPath $archivePath).Hash -ne $checksum) {
    throw 'The Windows dashboard archive checksum does not match.'
}

$testDir = Join-Path ([IO.Path]::GetTempPath()) "Solidtime package $([guid]::NewGuid())"
$previousBinary = $env:SOLIDTIME_TUI_TEST_BIN
try {
    Expand-Archive -LiteralPath $archivePath -DestinationPath $testDir
    $bundle = Join-Path $testDir ([IO.Path]::GetFileNameWithoutExtension($archiveName))
    $source = (Get-Content -LiteralPath (Join-Path $bundle '.backend/source-commit') -Raw).Trim()
    if ($source -ne (git -C $repo rev-parse HEAD)) {
        throw 'The archive was built from a different commit.'
    }

    $env:SOLIDTIME_TUI_TEST_BIN = Join-Path $bundle 'solidtime-tui.exe'
    if ((& $env:SOLIDTIME_TUI_TEST_BIN --version) -cne "solidtime-tui $version" -or $LASTEXITCODE -ne 0) {
        throw 'The packaged dashboard executable has the wrong version.'
    }
    $help = & (Join-Path $bundle 'solidtime.cmd') dashboard --help | Out-String
    if ($LASTEXITCODE -ne 0 -or $help -notmatch 'Open the Solidtime terminal dashboard') {
        throw 'The portable solidtime launcher could not start the bundled CLI.'
    }

    Push-Location -LiteralPath $repo
    try {
        node ./node_modules/vitest/vitest.mjs run --config tui/tests/vitest.config.ts `
            -t "reads the CLI's local timer and stops it from the dashboard"
        if ($LASTEXITCODE -ne 0) {
            throw 'The Windows terminal test failed.'
        }
    } finally {
        Pop-Location
    }
} finally {
    $env:SOLIDTIME_TUI_TEST_BIN = $previousBinary
    if (Test-Path -LiteralPath $testDir) {
        Remove-Item -LiteralPath $testDir -Recurse -Force
    }
}

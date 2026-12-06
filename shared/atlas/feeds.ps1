# Applies shared/atlas/feeds.tsv to shared/atlas/outlets.tsv (spec: sources.md 3.1).
#
# feeds.tsv is kept by hand: the feeds of large outlets that Wikidata does not list (P1019) and
# whose home pages turn programs away, each one checked live when it was added. An outlet whose
# website is the home page of a listed host (without "www.") takes that feed; a section of the
# site (bbc.co.uk/radiokent) keeps its own. build.ps1 runs this last; run it
# alone after editing feeds.tsv:
#   pwsh shared/atlas/feeds.ps1
param([string]$Atlas = (Join-Path $PSScriptRoot 'outlets.tsv'))
$ErrorActionPreference = 'Stop'
$feeds = @{}
foreach ($line in (Get-Content (Join-Path $PSScriptRoot 'feeds.tsv') -Encoding utf8 | Select-Object -Skip 1)) {
    $parts = $line -split "`t"
    if ($parts.Count -ge 2 -and $parts[1] -like 'http*') { $feeds[$parts[0].ToLowerInvariant()] = $parts[1] }
}
$lines = [IO.File]::ReadAllLines($Atlas, [Text.UTF8Encoding]::new($false))
$set = 0
for ($i = 1; $i -lt $lines.Length; $i++) {
    $cells = [Collections.Generic.List[string]]($lines[$i] -split "`t")
    while ($cells.Count -lt 13) { $cells.Add('') }
    try { $u = [Uri]$cells[2]; $hostKey = $u.Host.ToLowerInvariant() -replace '^www\.', '' } catch { continue }
    if ($u.AbsolutePath -ne '/' -or $u.Query -ne '') { continue }
    if ($feeds.ContainsKey($hostKey) -and $cells[12] -ne $feeds[$hostKey]) {
        $cells[12] = $feeds[$hostKey]
        $lines[$i] = $cells -join "`t"
        $set++
    }
}
[IO.File]::WriteAllLines($Atlas, $lines, [Text.UTF8Encoding]::new($false))
Write-Host "Set $set feeds from feeds.tsv"

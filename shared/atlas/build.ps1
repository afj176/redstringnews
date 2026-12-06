# Builds shared/atlas/outlets.tsv, the source atlas that ships with the app (spec: sources.md 3).
#
# Maintainer tool, run before a release when the atlas should be refreshed:
#   pwsh shared/atlas/build.ps1
# It asks the Wikidata query service (CC0 data) for news outlets that have an official website,
# one class at a time so no query runs into the service's 60-second limit, and writes one row per
# outlet. Nothing about the person running it is sent.
param([string]$Out = (Join-Path $PSScriptRoot 'outlets.tsv'))
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$headers = @{ 'User-Agent' = 'RedStringNews/1.0 atlas builder (desktop investigative newsroom)'; 'Accept' = 'application/sparql-results+json' }

# Wikidata class → atlas kind (sources.md 3.1).
$classes = [ordered]@{
    Q11032 = 'paper'; Q1110794 = 'paper'; Q1868552 = 'paper'; Q2305295 = 'paper'; Q106651444 = 'paper'
    Q4736543 = 'paper'; Q2138556 = 'paper'; Q1153191 = 'online'; Q17232649 = 'online'; Q1193236 = 'online'
    Q1616075 = 'broadcast'; Q14350 = 'broadcast'; Q2001305 = 'channel'; Q15265344 = 'broadcast'; Q1126006 = 'broadcast'
    Q192283 = 'wire'; Q1684600 = 'magazine'
}
# Websites that are catalogue entries, archives or social profiles, not the outlet's own site.
$skip = 'loc\.gov|archive\.org|wikipedia\.org|wikidata\.org|facebook\.com|twitter\.com|x\.com|instagram\.com|youtube\.com|linkedin\.com|issuu\.com|newspapers\.com|chroniclingamerica|trove\.nla|gallica\.bnf|delpher\.nl|europeana\.eu|google\.|books\.|worldcat\.org|hathitrust|nla\.gov\.au|bl\.uk|anno\.onb|e-newspaperarchives|digi\.kansalliskirjasto|tiktok\.com|t\.me/|vk\.com|ok\.ru|blogspot\.|wordpress\.com/|web\.archive|crl\.edu|softlineweb\.com'

function Ask([string]$query, [string]$what) {
    foreach ($try in 1..4) {
        try {
            $result = Invoke-RestMethod -Method Post -Uri 'https://query.wikidata.org/sparql' -Headers $headers -Body @{ query = $query } -TimeoutSec 150
            if ($result.results) { return $result.results.bindings }
            throw 'no results object (the query probably timed out)'
        } catch {
            Write-Host "  $what attempt $try failed: $($_.Exception.Message)"
            Start-Sleep -Seconds (20 * $try)
        }
    }
    throw "Wikidata did not answer for $what."
}

# Step 1, per class: only the items, their websites and how many Wikipedias write about them. This
# is light enough for the largest class (newspapers) to finish well inside the time limit.
$rows = @{}
foreach ($cls in $classes.Keys) {
    $kind = $classes[$cls]
    $list = Ask @"
SELECT ?o ?site ?links WHERE {
  ?o wdt:P31 wd:$cls ; wdt:P856 ?site ; wikibase:sitelinks ?links .
  FILTER NOT EXISTS { ?o wdt:P576 ?ended }
}
"@ $cls
    foreach ($b in $list) {
        $id = $b.o.value -replace '^.*/', ''
        $site = $b.site.value.Trim()
        if ($site -notmatch '^https?://' -or $site -match $skip) { continue }
        if ($cls -eq 'Q14350' -and [int]$b.links.value -lt 3) { continue } # most radio stations play music
        if (-not $rows.ContainsKey($id)) {
            $rows[$id] = [ordered]@{ id = $id; name = ''; sites = [Collections.Generic.List[string]]::new(); lat = ''; lon = ''; located = ''; feed = ''; place = ''; country = ''; langs = [Collections.Generic.List[string]]::new(); kind = $kind; owner = ''; links = [int]$b.links.value }
        }
        if (-not $rows[$id].sites.Contains($site)) { $rows[$id].sites.Add($site) }
    }
    Write-Host ("{0} ({1}): {2} rows, {3} outlets so far" -f $cls, $kind, @($list).Count, $rows.Count)
    Start-Sleep -Seconds 3
}

# Step 2, 300 items at a time: names, where they are, country, languages and owner. Coordinates come
# from the place of publication (P291), else the headquarters (P159), else the place it is in (P131).
$ids = @($rows.Keys)
for ($i = 0; $i -lt $ids.Count; $i += 300) {
    $batch = $ids[$i..([math]::Min($i + 299, $ids.Count - 1))]
    $values = ($batch | ForEach-Object { "wd:$_" }) -join ' '
    $details = Ask @"
SELECT ?o ?oLabel ?pc ?pLabel ?hc ?hLabel ?ic ?iLabel ?iso ?lang ?ownerLabel ?feed WHERE {
  VALUES ?o { $values }
  OPTIONAL { ?o wdt:P291 ?p . ?p wdt:P625 ?pc . }
  OPTIONAL { ?o wdt:P159 ?h . ?h wdt:P625 ?hc . }
  OPTIONAL { ?o wdt:P131 ?i . ?i wdt:P625 ?ic . }
  OPTIONAL { ?o wdt:P17 ?c . ?c wdt:P297 ?iso . }
  OPTIONAL { ?o wdt:P407 ?l . ?l wdt:P218 ?lang . }
  OPTIONAL { ?o wdt:P127 ?owner . }
  OPTIONAL { ?o wdt:P1019 ?feed . }
  SERVICE wikibase:label { bd:serviceParam wikibase:language "en,mul". }
}
"@ "details $i"
    foreach ($b in $details) {
        $id = $b.o.value -replace '^.*/', ''
        $r = $rows[$id]
        if (-not $r) { continue }
        if ($r.name -eq '' -and $b.oLabel.value -ne $id) { $r.name = $b.oLabel.value }
        if ($r.lat -eq '') {
            foreach ($pair in @($b.pc, $b.pLabel, 'published'), @($b.hc, $b.hLabel, 'headquarters'), @($b.ic, $b.iLabel, 'in')) {
                if ($pair[0] -and $pair[0].value -match 'Point\(([-\d.]+) ([-\d.]+)\)') {
                    $r.lon = [math]::Round([double]$Matches[1], 4).ToString([Globalization.CultureInfo]::InvariantCulture)
                    $r.lat = [math]::Round([double]$Matches[2], 4).ToString([Globalization.CultureInfo]::InvariantCulture)
                    if ($pair[1] -and $pair[1].value -notmatch '^Q\d+$') { $r.place = $pair[1].value }
                    $r.located = $pair[2]
                    break
                }
            }
        }
        if ($b.feed -and $b.feed.value -match '^https?://\S+$' -and ($r.feed -eq '' -or ($b.feed.value -like 'https:*' -and $r.feed -notlike 'https:*'))) { $r.feed = $b.feed.value }
        if ($r.country -eq '' -and $b.iso) { $r.country = $b.iso.value }
        if ($b.lang -and -not $r.langs.Contains($b.lang.value)) { $r.langs.Add($b.lang.value) }
        if ($r.owner -eq '' -and $b.ownerLabel -and $b.ownerLabel.value -notmatch '^Q\d+$') { $r.owner = $b.ownerLabel.value }
    }
    if ($i % 3000 -eq 0) { Write-Host "details: $i of $($ids.Count)" }
    Start-Sleep -Seconds 1
}
# No name in English or as a multilingual name: left out.
foreach ($id in @($rows.Keys)) { if ($rows[$id].name -eq '') { $rows.Remove($id) } }

# One website per outlet: https before http, then the shortest. One outlet per website host:
# the one more Wikipedias write about.
function Clean([string]$s) { ($s -replace '[\t\r\n]+', ' ').Trim() }
$byHost = @{}
foreach ($r in $rows.Values) {
    $site = $r.sites | Sort-Object @{ e = { if ($_ -like 'https:*') { 0 } else { 1 } } }, @{ e = { $_.Length } } | Select-Object -First 1
    try { $u = [Uri]$site } catch { continue }
    $hostKey = $u.Host.ToLowerInvariant() -replace '^www\.', ''
    $key = $hostKey + ($u.AbsolutePath.TrimEnd('/').ToLowerInvariant())
    $r.site = $u.AbsoluteUri
    if (-not $byHost.ContainsKey($key) -or $byHost[$key].links -lt $r.links) { $byHost[$key] = $r }
}
$lines = [Collections.Generic.List[string]]::new()
$lines.Add("id`tname`tsite`tlat`tlon`tplace`tcountry`tlanguages`tkind`towner`tlinks`tlocated`tfeed")
foreach ($r in ($byHost.Values | Sort-Object { [int]($_.id.Substring(1)) })) {
    $lines.Add(((
        $r.id, (Clean $r.name), $r.site, $r.lat, $r.lon, (Clean $r.place), $r.country,
        (($r.langs | Sort-Object) -join ','), $r.kind, (Clean $r.owner), $r.links, $r.located, $r.feed
    ) -join "`t"))
}
[IO.File]::WriteAllLines($Out, $lines, [Text.UTF8Encoding]::new($false))
Write-Host "Wrote $($lines.Count - 1) outlets to $Out"

# Country names for the place picker (sources.md 3.1).
$countryQuery = 'SELECT ?iso ?cLabel WHERE { ?c wdt:P31 wd:Q6256 ; wdt:P297 ?iso . FILTER NOT EXISTS { ?c wdt:P576 ?ended } SERVICE wikibase:label { bd:serviceParam wikibase:language "en". } }'
$countries = Invoke-RestMethod -Method Post -Uri 'https://query.wikidata.org/sparql' -Headers $headers -TimeoutSec 150 -Body @{ query = $countryQuery }
$names = [ordered]@{}
foreach ($b in ($countries.results.bindings | Sort-Object { $_.iso.value })) {
    if (-not $names.Contains($b.iso.value)) { $names[$b.iso.value] = Clean $b.cLabel.value }
}
$countryLines = [Collections.Generic.List[string]]::new()
$countryLines.Add("iso`tname")
foreach ($k in $names.Keys) { $countryLines.Add("$k`t$($names[$k])") }
[IO.File]::WriteAllLines((Join-Path (Split-Path $Out) 'countries.tsv'), $countryLines, [Text.UTF8Encoding]::new($false))
Write-Host "Wrote $($countryLines.Count - 1) countries"

# The hand-kept feeds of large outlets (feeds.tsv) go in last.
& (Join-Path $PSScriptRoot 'feeds.ps1') -Atlas $Out

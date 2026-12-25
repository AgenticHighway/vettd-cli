$ErrorActionPreference = "Continue"
$bad = 0
function Check($name, $ok) { if ($ok) { Write-Host "OK   $name" } else { Write-Host "FAIL $name"; $script:bad++ } }
Write-Host "PowerShell $($PSVersionTable.PSVersion), console $([Console]::OutputEncoding.WebName)"
$readme = Get-Content -Raw tools\lens-preview\README.md
$block = [regex]::Match($readme, '(?s)```powershell\r?\n(.*?)```').Groups[1].Value -replace '(?m)^   ', ''
$dir = New-Item -ItemType Directory -Force "$env:RUNNER_TEMP\dl$($PSVersionTable.PSVersion.Major)"
Push-Location $dir
$block = $block -replace '(?m)^\.\\vettd-lens-preview-windows-amd64\.exe\s*$', '$script:ver = .\vettd-lens-preview-windows-amd64.exe --version'
Write-Host $block
try { Invoke-Expression $block; Check "README download, checksum and run: $script:ver" ($script:ver -eq "vettd-lens-preview 0.1.1") } catch { Check "README download: $_" $false }
Check "Get-FileHash form in Install" ((Get-FileHash .\vettd-lens-preview-windows-amd64.exe).Hash.Length -eq 64)
$env:CLAUDE_CONFIG_DIR = "C:\made up\claude"; $env:CODEX_HOME = "C:\made up\codex"
vettd-lens-preview --html > redirect.html
vettd-lens-preview --html | Out-File -Encoding utf8 outfile.html
$edge = "${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe"
foreach ($f in "redirect.html", "outfile.html") {
  $u = "file:///" + ((Join-Path $PWD $f) -replace '\\', '/')
  $dom = & $edge --headless --disable-gpu --no-first-run "--user-data-dir=$env:RUNNER_TEMP\edge" --virtual-time-budget=3000 --dump-dom $u 2>$null | Out-String
  $lead = [regex]::Match($dom, '<p class="lead">(.*?)</p>').Groups[1].Value
  Check "$f in Edge: $lead" ($lead -match "33 sessions")
}
$env:VETTD_LENS_TIMING = 1; vettd-lens-preview --source local --json --history > $null
Check "timing command, exit $LASTEXITCODE" ($LASTEXITCODE -eq 0)
$env:VETTD_LENS_TIMING = ""
$page = "$env:USERPROFILE\.vettd\lens\dashboard.html"
Remove-Item $page -ErrorAction SilentlyContinue
$out = vettd-lens-preview --open | Out-String
Check "--open, exit ${LASTEXITCODE}: $($out.Trim())" (($LASTEXITCODE -eq 0) -and (Test-Path $page))
Start-Sleep 4
$tabs = Get-Process msedge, chrome, firefox -ErrorAction SilentlyContinue | Select-Object -ExpandProperty ProcessName -Unique
Write-Host "browser processes after --open: $tabs"
$env:BROWSER = "C:\Windows\System32\where.exe"
vettd-lens-preview --open | Out-Null; Write-Host "BROWSER=where.exe exit $LASTEXITCODE"
$env:BROWSER = ""
$reset = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() + 3600
$in = '{"rate_limits":{"five_hour":{"used_percentage":23.4,"resets_at":' + $reset + '},"seven_day":{"used_percentage":41,"resets_at":' + ($reset + 86400) + '}}}'
$line = $in | vettd-lens-preview --relay
Check "relay line: $line" (($line -match "5h 23%") -and ($line -match "7d 41%"))
Set-Content "C:\made up\my status.cmd" "@echo my own line"
$line = $in | cmd /c 'vettd-lens-preview --relay --then "\"C:\made up\my status.cmd\""'
Check "relay --then, a script path with a space, from cmd: $line" ($line -match "my own line")
$w = (vettd-lens-preview --json | Out-String | ConvertFrom-Json).windows | Where-Object { $_.agent -eq "Claude" -and $_.name -eq "5-hour" }
Check "relay reading reaches --json: $($w.readings | ConvertTo-Json -Compress)" ($w.readings.Count -gt 0)
Pop-Location
if ($bad) { exit 1 }
exit 0

# Статистика скачиваний «Созвона»: GitHub Releases + клики malinkin.pro/download/sozvon
Write-Host "=== GitHub (sergeymalinkin/sozvon) ===" -ForegroundColor Cyan
$repo = gh api repos/sergeymalinkin/sozvon | ConvertFrom-Json
$rels = gh api repos/sergeymalinkin/sozvon/releases | ConvertFrom-Json
$totalExe = 0
Write-Host "Звёзды: $($repo.stargazers_count) | Форки: $($repo.forks_count)"
foreach ($r in $rels) {
    foreach ($a in $r.assets) {
        if ($a.name -like "*.exe") {
            $totalExe += [int]$a.download_count
            Write-Host "  $($r.tag_name) ($($a.name)): $($a.download_count) скачиваний"
        }
    }
}
Write-Host "Итого скачиваний .exe на GitHub: $totalExe" -ForegroundColor Green

Write-Host "`n=== Клики по malinkin.pro/download/sozvon (по источникам) ===" -ForegroundColor Cyan
ssh -J ams malinkin-vps "if [ -f ~/projects/landing/stats/sozvon-downloads.json ]; then cat ~/projects/landing/stats/sozvon-downloads.json; else echo 'Пока 0 кликов'; fi"

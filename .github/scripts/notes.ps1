# CHANGELOG.md에서 한 버전의 항목만 꺼낸다: notes.ps1 v1.5.0
param([Parameter(Mandatory)][string]$Tag)
$version = [regex]::Escape($Tag.TrimStart("v"))
$text = (Get-Content "$PSScriptRoot/../../CHANGELOG.md" -Raw -Encoding utf8) -replace "`r", ""
$found = [regex]::Match($text, "(?ms)^## $version\n(.*?)(?=^## |\z)")
if (-not $found.Success) { throw "CHANGELOG.md에 $Tag 항목이 없습니다" }
$found.Groups[1].Value.Trim()

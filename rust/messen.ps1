# Laufzeitmessung: echte Läufe mit Ollama, Ergebnisse in messung\laufzeit.jsonl
# Aufruf:  .\rust\messen.ps1   (Ollama muss laufen, Modelle geladen: mistral-nemo, mistral)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$bench = Join-Path $PSScriptRoot "harness-bench.exe"
$aus = Join-Path $root "messung\laufzeit.jsonl"
New-Item -ItemType Directory -Force (Split-Path $aus) | Out-Null
$faelle = @("F-2026-0815", "F-2026-1122-003455")
$konfig = @(
    @{ modell = "mistral-nemo"; ctx = 16384 },
    @{ modell = "mistral-nemo"; ctx = 8192 },
    @{ modell = "mistral"; ctx = 16384 }
)
foreach ($k in $konfig) {
    foreach ($f in $faelle) {
        & $bench messen $f $k.modell $k.ctx $aus
    }
}
"fertig: $aus"

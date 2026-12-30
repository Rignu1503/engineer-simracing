param([Parameter(Mandatory = $true)][string]$WavPath)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Speech

$recInfo = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers() |
    Where-Object { $_.Culture.TwoLetterISOLanguageName -eq "es" } |
    Select-Object -First 1

if (-not $recInfo) { exit 2 }

$engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine($recInfo.Id)
try {
    $phrases = New-Object System.Speech.Recognition.Choices
    $phrases.Add([string[]]@(
        "cuánto combustible me queda", "cuánto combustible tengo", "combustible", "gasolina",
        "cuántas vueltas puedo hacer", "cuántas vueltas quedan", "vueltas de autonomía", "autonomía",
        "cuánto falta para el final de la carrera", "cuánto tiempo queda", "cuánto queda de carrera",
        "diferencia con el primero", "diferencia con el líder", "a cuánto está el primero",
        "cuándo recomiendas entrar a boxes", "cuándo entro a boxes", "ventana de parada",
        "cómo está mi ritmo", "cómo voy de ritmo", "ritmo", "última vuelta", "mejor vuelta",
        "en qué curva pierdo más tiempo", "dónde estoy perdiendo tiempo", "dónde pierdo más tiempo",
        "cómo están los neumáticos", "neumáticos", "temperatura de neumáticos", "desgaste",
        "estado de la parada", "cuál es el plan de parada",
        "a qué velocidad voy", "velocidad", "en qué marcha voy", "revoluciones",
        "en qué posición voy", "cuál es mi posición en pista", "posición", "dame un resumen", "estado",
        "confirmo", "confirmado", "adelante", "cancela la parada", "cancelar", "aborta"
    ))
    $engine.LoadGrammar((New-Object System.Speech.Recognition.Grammar(
        (New-Object System.Speech.Recognition.GrammarBuilder($phrases))
    )))

    $pitBuilder = New-Object System.Speech.Recognition.GrammarBuilder
    $pitBuilder.Culture = $recInfo.Culture
    $pitBuilder.Append((New-Object System.Speech.Recognition.Choices([string[]]@(
        "prepara una parada", "prepara parada", "programa una parada", "quiero parar", "box", "parada"
    ))))

    $compoundOpt = New-Object System.Speech.Recognition.GrammarBuilder
    $compoundOpt.Culture = $recInfo.Culture
    $compoundOpt.Append((New-Object System.Speech.Recognition.Choices([string[]]@(
        "con", "con neumáticos", "neumáticos", "compuesto"
    ))))
    $compoundOpt.Append((New-Object System.Speech.Recognition.Choices([string[]]@(
        "soft", "medium", "hard", "blandos", "medios", "duros", "intermedios",
        "secos", "dry", "slicks", "lluvia", "wet", "mojado"
    ))))
    $pitBuilder.Append($compoundOpt, 0, 1)

    $liters = New-Object System.Collections.Generic.List[string]
    for ($i = 5; $i -le 120; $i += 5) {
        $liters.Add("$i litros")
        $liters.Add("y $i litros")
        $liters.Add("con $i litros")
        $liters.Add("$i de gasolina")
    }
    $pitBuilder.Append((New-Object System.Speech.Recognition.Choices($liters.ToArray())), 0, 1)

    $pitGrammar = New-Object System.Speech.Recognition.Grammar($pitBuilder)
    $pitGrammar.Priority = 2
    $engine.LoadGrammar($pitGrammar)

    $dictation = New-Object System.Speech.Recognition.DictationGrammar
    $dictation.Weight = 0.35
    $engine.LoadGrammar($dictation)

    $engine.SetInputToWaveFile($WavPath)
    $result = $engine.Recognize()
    if ($result -and $result.Confidence -ge 0.20) {
        [Console]::Out.WriteLine($result.Text)
    }
} finally {
    $engine.Dispose()
}

param([Parameter(Mandatory = $true)][string]$WavPath)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Speech
$info = [System.Speech.Recognition.SpeechRecognitionEngine]::InstalledRecognizers() |
    Where-Object { $_.Culture.TwoLetterISOLanguageName -eq 'es' } | Select-Object -First 1
if (-not $info) { [Console]::Error.WriteLine('NO_SPANISH_RECOGNIZER'); exit 3 }
$engine = New-Object System.Speech.Recognition.SpeechRecognitionEngine($info)
try {
    # Strict closed-domain race-radio grammar (NO DictationGrammar, which hallucinates random words under engine noise)
    $queries = @(
        'cuanto combustible me queda', 'cuanto combustible tengo', 'cuanta gasolina queda', 'combustible', 'gasolina',
        'cuantas vueltas puedo hacer', 'cuantas vueltas me quedan', 'vueltas de autonomia', 'autonomia',
        'cuando recomiendas entrar a boxes', 'cuando entro a boxes', 'en que vuelta paro', 'ventana de parada', 'boxes',
        'como esta mi ritmo', 'como voy de ritmo', 'ritmo',
        'como estan los neumaticos', 'estado de neumaticos', 'temperatura de neumaticos', 'neumaticos', 'gomas',
        'a que velocidad voy', 'velocidad', 'en que marcha voy',
        'en que posicion voy', 'posicion',
        'cual es mi mejor vuelta', 'mejor vuelta', 'cual fue mi ultima vuelta', 'ultima vuelta',
        'dame un resumen', 'resumen', 'estado de carrera',
        'en que curva pierdo mas tiempo', 'donde estoy perdiendo tiempo', 'donde pierdo mas tiempo',
        'en que curva pierdo tiempo', 'que curva me hace perder mas tiempo',
        'estado de la parada', 'como va la parada',
        'prepara una parada', 'prepara parada',
        'confirmo la parada', 'confirmo', 'confirmado', 'adelante',
        'cancela la parada', 'cancelar parada', 'cancela', 'aborta la parada'
    )

    $qChoices = New-Object System.Speech.Recognition.Choices
    $qChoices.Add([string[]]$queries)
    $qGb = New-Object System.Speech.Recognition.GrammarBuilder
    $qGb.Culture = $info.Culture
    $qGb.Append($qChoices)
    $engine.LoadGrammar((New-Object System.Speech.Recognition.Grammar($qGb)))

    # Parameterized pit-stop command grammar: "prepara (una) parada con <compuesto> (y <litros> litros)"
    $openers = New-Object System.Speech.Recognition.Choices @('prepara una parada', 'prepara parada', 'parada en boxes')
    $compounds = New-Object System.Speech.Recognition.Choices @(
        'con blandos', 'con medios', 'con duros', 'con lluvia', 'con secos', 'con intermedios',
        'con neumaticos blandos', 'con neumaticos medios', 'con neumaticos duros', 'con neumaticos de lluvia',
        'con soft', 'con medium', 'con hard', 'con dry', 'con wet', 'solo combustible', 'solo neumaticos'
    )
    $liters = New-Object System.Speech.Recognition.Choices @(
        'y 5 litros', 'y 10 litros', 'y 15 litros', 'y 20 litros', 'y 25 litros', 'y 30 litros',
        'y 35 litros', 'y 40 litros', 'y 45 litros', 'y 50 litros', 'y 60 litros', 'y 70 litros', 'y 80 litros'
    )

    $pitGb1 = New-Object System.Speech.Recognition.GrammarBuilder
    $pitGb1.Culture = $info.Culture
    $pitGb1.Append($openers)
    $pitGb1.Append($compounds)
    $engine.LoadGrammar((New-Object System.Speech.Recognition.Grammar($pitGb1)))

    $pitGb2 = New-Object System.Speech.Recognition.GrammarBuilder
    $pitGb2.Culture = $info.Culture
    $pitGb2.Append($openers)
    $pitGb2.Append($compounds)
    $pitGb2.Append($liters)
    $engine.LoadGrammar((New-Object System.Speech.Recognition.Grammar($pitGb2)))

    $pitGb3 = New-Object System.Speech.Recognition.GrammarBuilder
    $pitGb3.Culture = $info.Culture
    $pitGb3.Append($openers)
    $pitGb3.Append((New-Object System.Speech.Recognition.Choices @(
        'con 10 litros', 'con 15 litros', 'con 20 litros', 'con 25 litros', 'con 30 litros',
        'con 35 litros', 'con 40 litros', 'con 50 litros', 'con 60 litros'
    )))
    $engine.LoadGrammar((New-Object System.Speech.Recognition.Grammar($pitGb3)))

    $engine.SetInputToWaveFile($WavPath)
    $engine.BabbleTimeout = [TimeSpan]::FromSeconds(0)
    $engine.EndSilenceTimeout = [TimeSpan]::FromMilliseconds(450)
    $parts = New-Object System.Collections.Generic.List[string]
    for ($i = 0; $i -lt 4; $i++) {
        try { $result = $engine.Recognize() } catch { break }
        if ($null -eq $result) { break }
        if ($result.Text -and $result.Confidence -ge 0.35) { $parts.Add($result.Text) }
    }
    [Console]::Out.Write(($parts -join ' ').Trim())
}
finally {
    $engine.Dispose()
}

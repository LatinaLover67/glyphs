# Speech for the pretend microphone, made with the voice of Windows.
param([string]$To)
Add-Type -AssemblyName System.Speech
$speech = New-Object System.Speech.Synthesis.SpeechSynthesizer
$speech.SetOutputToWaveFile((Join-Path $PWD $To), (New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000, 'Sixteen', 'Mono')))
$text = New-Object System.Speech.Synthesis.PromptBuilder
$text.AppendBreak([TimeSpan]::FromSeconds(2))
$text.AppendText('Please click the magenta square on the right hand side.')
$text.AppendBreak([TimeSpan]::FromSeconds(8))
$speech.Speak($text)
$speech.Dispose()

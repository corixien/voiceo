# Creates a new Android release key and stores it as the four repository secrets the release
# workflow needs. Run it yourself in a terminal: it asks for a password, which stays on this PC
# and in GitHub's encrypted secrets. BACK UP the .jks file and the password: without both, no
# update can be installed over the app.
$ErrorActionPreference = "Stop"
$repo = "corixien/voiceo"
$dir = Join-Path $HOME ".voiceo-android"
$jks = Join-Path $dir "release.jks"
$alias = "voiceo"

foreach ($tool in "keytool", "gh") {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "$tool not found" }
}
# before anything is created or asked: without a login no secret can be set
gh auth token | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Zuerst 'gh auth login' ausfuehren, dann dieses Skript erneut starten." }
$reuse = Test-Path $jks

function Read-Plain($prompt) {
    $secure = Read-Host $prompt -AsSecureString
    [Runtime.InteropServices.Marshal]::PtrToStringBSTR([Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure))
}
if ($reuse) {
    Write-Host "Vorhandener Schluessel wird verwendet: $jks"
    $password = Read-Plain "Passwort dieses Schluessels"
} else {
    $password = Read-Plain "Neues Passwort (mindestens 6 Zeichen, ohne Umlaute)"
    if ($password.Length -lt 6 -or $password -match '[^\x20-\x7E]') { throw "Passwort zu kurz oder mit Sonderzeichen ausserhalb von ASCII." }
    if ($password -cne (Read-Plain "Passwort wiederholen")) { throw "Die Passwoerter sind verschieden." }
    New-Item -ItemType Directory -Force $dir | Out-Null
}

$env:VOICEO_NEW_KEY_PASSWORD = $password
try {
    if ($reuse) {
        keytool -list -keystore $jks -alias $alias -storepass:env VOICEO_NEW_KEY_PASSWORD | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Falsches Passwort (oder kein Schluessel '$alias' in der Datei). Nichts geaendert." }
    } else {
        keytool -genkeypair -keystore $jks -storetype PKCS12 -alias $alias -keyalg RSA -keysize 4096 `
            -validity 10000 -dname "CN=Voiceo" -storepass:env VOICEO_NEW_KEY_PASSWORD
        if ($LASTEXITCODE -ne 0) { throw "keytool ist fehlgeschlagen." }
    }
} finally {
    Remove-Item Env:VOICEO_NEW_KEY_PASSWORD
}

function Set-Secret($name, $value) {
    $value | gh secret set $name -R $repo
    if ($LASTEXITCODE -ne 0) { throw "Secret $name wurde nicht gesetzt. Starte das Skript erneut." }
}
Set-Secret "VOICEO_KEYSTORE_B64" ([Convert]::ToBase64String([IO.File]::ReadAllBytes($jks)))
Set-Secret "VOICEO_KEYSTORE_PASSWORD" $password
Set-Secret "VOICEO_KEY_ALIAS" $alias
Set-Secret "VOICEO_KEY_PASSWORD" $password

Write-Host "Fertig. Schluessel: $jks"
Write-Host "Jetzt sichern: diese Datei und das Passwort (z. B. im Passwortmanager)."

# Baut eine Android-Release-APK ueber GitHub, prueft den Signierschluessel und installiert sie auf dem Handy.
#
# Nutzung (eine PowerShell im Repo-Ordner):
#   powershell -ExecutionPolicy Bypass -File android\scripts\release-and-install.ps1 -Version 0.4.4
#
# Das Skript erstellt KEINE Schluessel und aendert KEINE GitHub-Secrets. Es bricht ab, wenn die APK
# mit einem anderen Schluessel signiert ist als dem auf dem Handy installierten ($ExpectedFingerprint).
# Eine Deinstallation (und damit Datenverlust) passiert nur mit -AllowUninstall.
param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$Serial = "R5CW60TH73W",
    [switch]$SkipPhone,
    [switch]$AllowUninstall,
    # Schluessel, mit dem die App auf dem Handy signiert ist (SHA-256, nur Hex).
    [string]$ExpectedFingerprint = "ECC3BB84132BC160FF9A9F08D1BCACD4F734113D6DCF8193C73D4E828CDD77F0"
)
$ErrorActionPreference = "Stop"

$Repo = "corixien/voiceo"
$Package = "dev.voiceo.app"
$Tag = "android-v$Version"
$Keytool = "C:\Program Files\Eclipse Adoptium\jdk-25.0.5.10002-hotspot\bin\keytool.exe"
$Adb = "adb"

function Step($text) { Write-Host "`n== $text" -ForegroundColor Cyan }

# Netzbefehle (GitHub) koennen kurz ausfallen (DNS): bis zu 5 Versuche.
function Invoke-Net([scriptblock]$cmd) {
    $result = ""
    for ($i = 1; $i -le 5; $i++) {
        # Fehlerausgabe nativer Programme nicht als Abbruch werten, nur den Exit-Code pruefen
        $old = $ErrorActionPreference
        $ErrorActionPreference = "Continue"
        try { $result = (& $cmd 2>&1 | Out-String) } finally { $ErrorActionPreference = $old }
        if ($LASTEXITCODE -eq 0) { return $result }
        Write-Host "Netz-Versuch $i fehlgeschlagen, neuer Versuch in 5 s ..." -ForegroundColor Yellow
        Start-Sleep -Seconds 5
    }
    throw "Netzwerk-Befehl dauerhaft fehlgeschlagen: $result"
}

Step "Vorab-Pruefungen"
foreach ($tool in "git", "gh") {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "$tool fehlt im PATH." }
}
gh auth status *> $null
if ($LASTEXITCODE -ne 0) { throw "Nicht bei GitHub angemeldet: zuerst 'gh auth login'." }

$secretNames = (gh secret list -R $Repo --json name -q '.[].name') -split "`n"
foreach ($need in "VOICEO_KEYSTORE_B64", "VOICEO_KEYSTORE_PASSWORD", "VOICEO_KEY_ALIAS", "VOICEO_KEY_PASSWORD") {
    if ($secretNames -notcontains $need) { throw "Secret $need fehlt im Repo $Repo." }
}

Invoke-Net { git fetch -q origin } | Out-Null
$remoteTag = Invoke-Net { git ls-remote --tags origin "refs/tags/$Tag" }
$tagExists = [bool]$remoteTag
if ((git status --porcelain).Count -gt 0) { throw "Arbeitskopie nicht sauber. Erst committen oder aufraeumen." }
$head = git rev-parse HEAD
$remote = (git rev-parse origin/main).Trim()
if ($head -ne $remote) { throw "Lokales main ist nicht auf origin/main. Erst 'git merge --ff-only origin/main'." }

Step "Tag $Tag auf origin/main setzen und pushen (startet den Release-Build)"
if ($tagExists) {
    # Tag schon vorhanden (z. B. nach einem Abbruch): dessen Build wird abgewartet, nichts neu gepusht
    Write-Host "Tag $Tag existiert schon auf GitHub, sein Build wird abgewartet."
} else {
    git tag $Tag origin/main
    Invoke-Net { git push -q origin $Tag } | Out-Null
}

Step "Build abwarten"
Start-Sleep -Seconds 15
$runs = (Invoke-Net { gh run list -R $Repo --workflow android-release.yml --limit 20 --json databaseId,headBranch }) | ConvertFrom-Json
$runId = ($runs | Where-Object { $_.headBranch -eq $Tag } | Select-Object -First 1).databaseId
if (-not $runId) { throw "Kein Build-Lauf fuer $Tag gefunden." }
$run = (Invoke-Net { gh run view $runId -R $Repo --json status,conclusion }) | ConvertFrom-Json
if ($run.status -ne "completed") { gh run watch $runId -R $Repo --exit-status | Out-Null }
$conclusion = (Invoke-Net { gh run view $runId -R $Repo --json conclusion -q .conclusion }).Trim()
if ($conclusion -ne "success") { throw "Build nicht erfolgreich ($conclusion): gh run view $runId -R $Repo --log-failed" }

Step "APK herunterladen"
$dir = Join-Path $env:TEMP "voiceo-release-$Version"
New-Item -ItemType Directory -Force $dir | Out-Null
Invoke-Net { gh release download $Tag -R $Repo --pattern "*.apk" --dir $dir --clobber } | Out-Null
$apk = (Get-ChildItem $dir -Filter *.apk | Select-Object -First 1).FullName
if (-not $apk) { throw "Keine APK im Release $Tag." }

Step "Signierschluessel pruefen"
$certText = & $Keytool -printcert -jarfile $apk 2>&1 | Out-String
$m = [regex]::Match($certText, "SHA256:\s*([0-9A-F:]+)")
if (-not $m.Success) { throw "Zertifikat der APK nicht lesbar:`n$certText" }
$got = $m.Groups[1].Value -replace ":", ""
Write-Host "APK-Zertifikat: $got"
if ($got -ne $ExpectedFingerprint) {
    throw "Falscher Schluessel: APK ist mit $got signiert, das Handy hat $ExpectedFingerprint. Nicht installiert. Die GitHub-Secrets passen nicht zum Handy-Schluessel."
}
Write-Host "Schluessel stimmt mit dem Handy ueberein."
Write-Host "APK: $apk"

if ($SkipPhone) { Write-Host "`n-SkipPhone: nicht auf dem Handy installiert."; return }

Step "Auf dem Handy installieren ($Serial)"
$devices = & $Adb devices 2>$null
if (($devices | Out-String) -notmatch "$Serial\s+device") { throw "Handy $Serial nicht verbunden (adb devices)." }
$out = & $Adb -s $Serial install -r $apk 2>&1 | Out-String
if ($out -match "Success") {
    Write-Host "Installiert."
} elseif ($out -match "UPDATE_INCOMPATIBLE" -or $out -match "VERSION_DOWNGRADE") {
    if (-not $AllowUninstall) {
        throw "Update nicht moeglich: $($out.Trim()). Mit -AllowUninstall deinstallieren (Daten der App gehen verloren)."
    }
    Write-Host "Deinstalliere $Package (Daten gehen verloren) ..." -ForegroundColor Yellow
    & $Adb -s $Serial uninstall $Package | Out-Null
    $out = & $Adb -s $Serial install $apk 2>&1 | Out-String
    if ($out -notmatch "Success") { throw "Installation nach Deinstallation fehlgeschlagen: $out" }
    Write-Host "Installiert (nach Deinstallation)."
} else {
    throw "Installation fehlgeschlagen: $($out.Trim())"
}

$ver = & $Adb -s $Serial shell dumpsys package $Package 2>$null | Select-String "versionName" | Select-Object -First 1
Write-Host "Auf dem Handy: $($ver.ToString().Trim())"
Write-Host "`nFertig."

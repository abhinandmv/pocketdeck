# PocketDeck installer for Windows (PowerShell):
#
#   irm https://raw.githubusercontent.com/abhinandmv/pocketdeck/main/install.ps1 | iex
#
# Downloads the latest release, checks every file against the release's SHA256SUMS.txt, installs
# the desktop app, and installs the phone app over USB if a phone is plugged in. Running it again
# updates or repairs PocketDeck; settings, pairings, Pages and the Media library are kept. After
# that the apps update themselves.
#
# Optional settings (environment variables):
#   POCKETDECK_START_AT_LOGIN  yes or no, instead of being asked
#   GITHUB_TOKEN               a token for GitHub's API (only sent to api.github.com)

# Everything is inside one function, called on the last line: a download cut short runs nothing.
function Install-PocketDeck {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # Invoke-WebRequest is far slower with the progress bar
    $repo = 'abhinandmv/pocketdeck'
    $work = Join-Path ([IO.Path]::GetTempPath()) ("pocketdeck-" + [guid]::NewGuid())
    New-Item -ItemType Directory $work | Out-Null

    function Fail($message) { Write-Host "Error: $message" -ForegroundColor Red; throw $message }

    # The token (if any) goes to api.github.com only; the redirect to file storage doesn't get it.
    function Api($accept, $url, $outFile) {
        $headers = @{ Accept = $accept; 'User-Agent' = 'PocketDeck-installer' }
        if ($env:GITHUB_TOKEN) { $headers.Authorization = "Bearer $env:GITHUB_TOKEN" }
        if ($outFile) { Invoke-WebRequest -Uri $url -Headers $headers -OutFile $outFile -UseBasicParsing }
        else { Invoke-RestMethod -Uri $url -Headers $headers }
    }

    try {
        Write-Host 'Finding the latest PocketDeck...'
        try { $release = Api 'application/vnd.github+json' "https://api.github.com/repos/$repo/releases/latest" }
        catch { Fail "Couldn't reach GitHub's release list. (While the repository is private, set GITHUB_TOKEN.)" }
        $version = $release.tag_name.TrimStart('v')
        Write-Host "PocketDeck $version"

        $sumsAsset = $release.assets | Where-Object name -eq 'SHA256SUMS.txt'
        if (-not $sumsAsset) { Fail 'The latest release has no SHA256SUMS.txt.' }
        $sumsFile = Join-Path $work 'SHA256SUMS.txt'
        Api 'application/octet-stream' $sumsAsset.url $sumsFile
        $sums = @{}
        foreach ($line in Get-Content $sumsFile) {
            $hash, $name = $line -split '\s+\*?', 2
            if ($name) { $sums[$name.Trim()] = $hash.ToLower() }
        }

        # Downloads a release file and stops if it doesn't match SHA256SUMS.txt.
        function Fetch($name) {
            $asset = $release.assets | Where-Object name -eq $name
            if (-not $asset) { Fail "The latest release has no $name." }
            $file = Join-Path $work $name
            Api 'application/octet-stream' $asset.url $file
            $actual = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
            if (-not $sums.ContainsKey($name)) { Fail "$name isn't listed in SHA256SUMS.txt." }
            if ($sums[$name] -ne $actual) {
                Fail "$name doesn't match its checksum (expected $($sums[$name]), got $actual). Nothing was installed. Try again; if it keeps happening, please open an issue."
            }
            $file
        }

        $answer = $env:POCKETDECK_START_AT_LOGIN
        if (-not $answer) { $answer = Read-Host 'Start PocketDeck when you log in, so your phones connect by themselves? [Y/n]' }
        $login = if ($answer -match '^[nN]') { '--no-start-at-login' } else { '--start-at-login' }

        $setup = Fetch "PocketDeck_${version}_x64-setup.exe"
        Write-Host 'Installing PocketDeck...'
        Get-Process | Where-Object { $_.Path -like '*\PocketDeck\*' } | Stop-Process -Force -ErrorAction SilentlyContinue
        # /S: no installer windows. It installs for this user only, so no admin prompt.
        Start-Process $setup -ArgumentList '/S' -Wait
        $exe = Get-ChildItem (Join-Path $env:LOCALAPPDATA 'PocketDeck') -Filter *.exe |
            Where-Object Name -notlike 'uninstall*' | Select-Object -First 1
        if (-not $exe) { Fail "PocketDeck didn't install (no app in $env:LOCALAPPDATA\PocketDeck)." }
        Start-Process $exe.FullName -ArgumentList $login

        # The phone app, over USB.
        $apk = "PocketDeck-$version.apk"
        $adb = @("$env:ANDROID_HOME\platform-tools\adb.exe", "$env:LOCALAPPDATA\Android\Sdk\platform-tools\adb.exe") |
            Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
        if (-not $adb) { $adb = (Get-Command adb -ErrorAction SilentlyContinue).Source }
        if (-not $adb) {
            # PocketDeck downloads Google's adb by itself, then offers to install the phone app.
            Write-Host "To put the app on your phone: plug it in with USB debugging on, and click Install in PocketDeck's"
            Write-Host "Settings. Or download $apk on the phone from https://github.com/$repo/releases/latest"
        } else {
            $serials = & $adb devices | Select-Object -Skip 1 | Where-Object { $_ -match '\tdevice$' } | ForEach-Object { ($_ -split '\t')[0] }
            if (-not $serials) {
                Write-Host 'No phone plugged in with USB debugging on. Plug one in and run this again, or download'
                Write-Host "$apk on the phone from https://github.com/$repo/releases/latest"
            } else {
                $apkFile = Fetch $apk
                foreach ($serial in $serials) {
                    Write-Host "Installing the phone app on $serial..."
                    # -r keeps the app's data. Never uninstalls: if Android refuses, the phone keeps its app.
                    & $adb -s $serial install -r $apkFile
                    if ($LASTEXITCODE -ne 0) {
                        Write-Host "Android refused to install it on $serial (see above). If it says INSTALL_FAILED_UPDATE_INCOMPATIBLE,"
                        Write-Host 'the phone has a PocketDeck app built from source: uninstall it on the phone, then run this again.'
                    }
                }
            }
        }
        Write-Host 'Done. PocketDeck is running; plug in your phone (with USB debugging on) to connect it.' -ForegroundColor Green
    } finally {
        Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
    }
}

Install-PocketDeck

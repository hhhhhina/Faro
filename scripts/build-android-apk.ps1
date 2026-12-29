param(
    [switch]$DebugBuild
)

$ErrorActionPreference = "Stop"

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = Split-Path -Parent $ScriptDir
$AppDir = Join-Path $RepoRoot "apps\app"

$JavaHome = if ($env:JAVA_HOME) { $env:JAVA_HOME } else { "D:\Develop\jdk-17" }
$AndroidHome = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { "D:\Develop\android-sdk" }
$NdkVersion = "27.2.12479018"
$NdkHome = if ($env:NDK_HOME) { $env:NDK_HOME } else { Join-Path $AndroidHome "ndk\$NdkVersion" }
$NdkBin = Join-Path $NdkHome "toolchains\llvm\prebuilt\windows-x86_64\bin"

if (-not (Test-Path $JavaHome)) {
    throw "JAVA_HOME not found: $JavaHome"
}
if (-not (Test-Path $AndroidHome)) {
    throw "ANDROID_HOME not found: $AndroidHome"
}
if (-not (Test-Path $NdkBin)) {
    throw "Android NDK toolchain bin directory not found: $NdkBin"
}

# Bypass dead local Windows proxy when fetching npm/Cargo/Gradle dependencies if needed.
Remove-Item Env:*PROXY* -ErrorAction SilentlyContinue
$env:NO_PROXY = "rsproxy.cn,registry.npmmirror.com,maven.aliyun.com,mirrors.cloud.tencent.com,dl.google.com"
$env:no_proxy = $env:NO_PROXY
$env:GRADLE_OPTS = "-Djava.net.useSystemProxies=false"

$env:JAVA_HOME = $JavaHome
$env:ANDROID_HOME = $AndroidHome
$env:ANDROID_SDK_ROOT = $AndroidHome
$env:NDK_HOME = $NdkHome

$env:CC_aarch64_linux_android = Join-Path $NdkBin "aarch64-linux-android26-clang.cmd"
$env:CXX_aarch64_linux_android = Join-Path $NdkBin "aarch64-linux-android26-clang++.cmd"
$env:AR_aarch64_linux_android = Join-Path $NdkBin "llvm-ar.exe"
$env:RANLIB_aarch64_linux_android = Join-Path $NdkBin "llvm-ranlib.exe"
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $NdkBin "aarch64-linux-android26-clang.cmd"

if (-not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = Join-Path $RepoRoot "target"
}

$extraPaths = @(
    "$env:USERPROFILE\.cargo\bin",
    $NdkBin,
    (Join-Path $JavaHome "bin"),
    (Join-Path $AndroidHome "platform-tools"),
    "D:\Develop\mingw64\bin"
) | Where-Object { Test-Path $_ }
$env:PATH = (($extraPaths -join ";") + ";" + $env:PATH)

if (-not (Get-Command cmake -ErrorAction SilentlyContinue)) {
    throw "cmake not found on PATH (required for Android native dependencies such as aws-lc-sys / ring / sqlite)."
}

function New-RandomKeystorePassword {
    $chars = "abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789"
    $bytes = New-Object byte[] 24
    [System.Security.Cryptography.RandomNumberGenerator]::Fill($bytes)
    $sb = New-Object System.Text.StringBuilder
    foreach ($b in $bytes) {
        [void]$sb.Append($chars[$b % $chars.Length])
    }
    return $sb.ToString()
}

function Resolve-BuildToolsDir {
    param([string]$SdkRoot)
    $preferred = Join-Path $SdkRoot "build-tools\36.0.0"
    if (Test-Path (Join-Path $preferred "apksigner.bat")) {
        return $preferred
    }
    $btRoot = Join-Path $SdkRoot "build-tools"
    if (Test-Path $btRoot) {
        $candidates = Get-ChildItem -Path $btRoot -Directory | Sort-Object Name -Descending
        foreach ($dir in $candidates) {
            if (Test-Path (Join-Path $dir.FullName "apksigner.bat")) {
                return $dir.FullName
            }
        }
    }
    throw "Android SDK build-tools with apksigner.bat not found under $btRoot"
}

function Ensure-ReleaseKeystore {
    param([string]$JdkHome)
    if ($env:DIDA_KEYSTORE_PATH) {
        if (-not (Test-Path $env:DIDA_KEYSTORE_PATH)) {
            throw "DIDA_KEYSTORE_PATH does not exist: $($env:DIDA_KEYSTORE_PATH)"
        }
        if (-not $env:DIDA_KEYSTORE_PASS -or -not $env:DIDA_KEY_ALIAS -or -not $env:DIDA_KEY_PASS) {
            throw "DIDA_KEYSTORE_PATH is set, so DIDA_KEYSTORE_PASS, DIDA_KEY_ALIAS, and DIDA_KEY_PASS must also be set."
        }
        Write-Host "[build-android-apk] Using caller-provided release keystore: $($env:DIDA_KEYSTORE_PATH)"
        return
    }

    $localDir = Join-Path $env:USERPROFILE ".didalike"
    $keystorePath = Join-Path $localDir "android-local-release.jks"
    $keystoreEnvPath = Join-Path $localDir "android-local-release.env"
    New-Item -ItemType Directory -Force -Path $localDir | Out-Null

    if ((Test-Path $keystorePath) -and (Test-Path $keystoreEnvPath)) {
        $loaded = @{}
        foreach ($line in Get-Content -Path $keystoreEnvPath) {
            $trimmed = $line.Trim()
            if (-not $trimmed -or $trimmed.StartsWith("#")) { continue }
            $idx = $trimmed.IndexOf("=")
            if ($idx -gt 0) {
                $k = $trimmed.Substring(0, $idx).Trim()
                $v = $trimmed.Substring($idx + 1).Trim()
                $loaded[$k] = $v
            }
        }
        $env:DIDA_KEYSTORE_PATH = $keystorePath
        $env:DIDA_KEYSTORE_PASS = $loaded["DIDA_KEYSTORE_PASS"]
        $env:DIDA_KEY_ALIAS = if ($loaded["DIDA_KEY_ALIAS"]) { $loaded["DIDA_KEY_ALIAS"] } else { "didalike" }
        $env:DIDA_KEY_PASS = if ($loaded["DIDA_KEY_PASS"]) { $loaded["DIDA_KEY_PASS"] } else { $loaded["DIDA_KEYSTORE_PASS"] }
        if (-not $env:DIDA_KEYSTORE_PASS) {
            throw "Existing keystore env file is missing DIDA_KEYSTORE_PASS: $keystoreEnvPath"
        }
        Write-Host "[build-android-apk] Using persistent local release keystore: $keystorePath"
        return
    }

    if ((Test-Path $keystorePath) -and -not (Test-Path $keystoreEnvPath)) {
        throw "Local keystore exists at $keystorePath but credential file $keystoreEnvPath is missing. Provide DIDA_KEYSTORE_* env vars or remove the orphaned keystore."
    }

    $keytool = Join-Path $JdkHome "bin\keytool.exe"
    if (-not (Test-Path $keytool)) {
        throw "keytool.exe not found: $keytool"
    }

    $password = New-RandomKeystorePassword
    $alias = "didalike"
    Write-Host "[build-android-apk] Provisioning persistent local release keystore outside repo: $keystorePath"
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        & $keytool -genkeypair -noprompt -v `
            -keystore $keystorePath `
            -storetype JKS `
            -keyalg RSA `
            -keysize 2048 `
            -validity 10000 `
            -alias $alias `
            -storepass $password `
            -keypass $password `
            -dname "CN=DidaLike Local,OU=Personal,O=DidaLike,L=Local,ST=Local,C=CN"
        $ktExit = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $prevEap
    }
    if ($ktExit -ne 0 -or -not (Test-Path $keystorePath)) {
        throw "keytool failed to generate local release keystore (exit code $ktExit)"
    }

    @(
        "DIDA_KEYSTORE_PASS=$password"
        "DIDA_KEY_ALIAS=$alias"
        "DIDA_KEY_PASS=$password"
    ) | Set-Content -Path $keystoreEnvPath -Encoding UTF8

    $env:DIDA_KEYSTORE_PATH = $keystorePath
    $env:DIDA_KEYSTORE_PASS = $password
    $env:DIDA_KEY_ALIAS = $alias
    $env:DIDA_KEY_PASS = $password
}

if (-not $DebugBuild) {
    Ensure-ReleaseKeystore -JdkHome $JavaHome
}

Push-Location $AppDir
try {
    # Note: tauri.conf.json beforeBuildCommand already executes `npm run build`.
    $tauriArgs = @("tauri", "android", "build", "--apk", "--target", "aarch64")
    if ($DebugBuild) {
        $tauriArgs += "--debug"
    }
    Write-Host "[build-android-apk] Running: npx $($tauriArgs -join ' ')"
    & npx @tauriArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Tauri Android build failed with exit code $LASTEXITCODE"
    }
}
finally {
    Pop-Location
}

$genApkDir = Join-Path $AppDir "src-tauri\gen\android\app\build\outputs\apk"
if (-not (Test-Path $genApkDir)) {
    throw "Expected APK output directory not found: $genApkDir"
}

$buildToolsDir = Resolve-BuildToolsDir -SdkRoot $AndroidHome
$apkSigner = Join-Path $buildToolsDir "apksigner.bat"
$zipAlign = Join-Path $buildToolsDir "zipalign.exe"

if ($DebugBuild) {
    $apks = Get-ChildItem -Path $genApkDir -Recurse -Filter "*debug*.apk" | Sort-Object LastWriteTime -Descending
    if (-not $apks) {
        throw "No debug APK artifacts found under $genApkDir"
    }
    $primaryApk = $apks[0].FullName
} else {
    $releaseApks = Get-ChildItem -Path $genApkDir -Recurse -Filter "*release*.apk" | Sort-Object LastWriteTime -Descending
    $signedRelease = $releaseApks | Where-Object { $_.Name -notlike "*-unsigned.apk" }
    if ($signedRelease) {
        $primaryApk = $signedRelease[0].FullName
    } else {
        $unsigned = $releaseApks | Where-Object { $_.Name -like "*-unsigned.apk" }
        if (-not $unsigned) {
            throw "No release APK artifacts found under $genApkDir"
        }
        $unsignedPath = $unsigned[0].FullName
        $alignedPath = $unsignedPath -replace "-unsigned\.apk$", "-aligned.apk"
        $signedPath = $unsignedPath -replace "-unsigned\.apk$", ".apk"
        Write-Host "[build-android-apk] Gradle emitted unsigned APK; running zipalign + apksigner fallback..."
        & $zipAlign -f -p 4 $unsignedPath $alignedPath
        if ($LASTEXITCODE -ne 0) {
            throw "zipalign failed with exit code $LASTEXITCODE"
        }
        & $apkSigner sign `
            --ks $env:DIDA_KEYSTORE_PATH `
            --ks-key-alias $env:DIDA_KEY_ALIAS `
            --ks-pass "env:DIDA_KEYSTORE_PASS" `
            --key-pass "env:DIDA_KEY_PASS" `
            --out $signedPath `
            $alignedPath
        if ($LASTEXITCODE -ne 0) {
            throw "apksigner sign failed with exit code $LASTEXITCODE"
        }
        Remove-Item -Force -ErrorAction SilentlyContinue $alignedPath
        $primaryApk = $signedPath
    }
}

Write-Host "[build-android-apk] Verifying APK signature via apksigner:"
& $apkSigner verify --verbose $primaryApk
if ($LASTEXITCODE -ne 0) {
    throw "APK signature verification failed for $primaryApk (exit code $LASTEXITCODE)"
}

$apkInfo = Get-Item $primaryApk
$sizeMb = [Math]::Round($apkInfo.Length / 1MB, 2)
Write-Host ("[build-android-apk] Verified signed APK: {0} ({1} MB)" -f $apkInfo.FullName, $sizeMb)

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

Push-Location $AppDir
try {
    Write-Host "[build-android-apk] Building frontend assets..."
    & npm run build
    if ($LASTEXITCODE -ne 0) {
        throw "Frontend build failed with exit code $LASTEXITCODE"
    }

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

$apks = Get-ChildItem -Path $genApkDir -Recurse -Filter "*.apk" | Sort-Object LastWriteTime -Descending
if (-not $apks) {
    throw "No APK artifacts found under $genApkDir"
}

Write-Host "[build-android-apk] Built APK artifact(s):"
foreach ($apk in $apks) {
    $sizeMb = [Math]::Round($apk.Length / 1MB, 2)
    Write-Host ("  - {0} ({1} MB)" -f $apk.FullName, $sizeMb)
}

param(
    [switch]$AssembleApk
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($env:ANDROID_HOME) -or -not (Test-Path $env:ANDROID_HOME)) {
    $sdkCandidates = @(
        $env:ANDROID_SDK_ROOT,
        "$env:LOCALAPPDATA\Android\Sdk",
        "C:\Android\Sdk"
    )
    $detectedSdk = $sdkCandidates |
        Where-Object { -not [string]::IsNullOrWhiteSpace($_) -and (Test-Path $_) } |
        Where-Object {
            (Test-Path (Join-Path $_ "platforms")) -or (Test-Path (Join-Path $_ "platform-tools"))
        } |
        Select-Object -First 1

    if ($detectedSdk) {
        $env:ANDROID_HOME = $detectedSdk
        $env:ANDROID_SDK_ROOT = $detectedSdk
        Write-Host "Using detected ANDROID_HOME: $env:ANDROID_HOME"
    }
}

if (([string]::IsNullOrWhiteSpace($env:ANDROID_NDK_HOME) -or -not (Test-Path $env:ANDROID_NDK_HOME)) -and -not [string]::IsNullOrWhiteSpace($env:ANDROID_HOME)) {
    $ndkRoot = Join-Path $env:ANDROID_HOME "ndk"
    if (Test-Path $ndkRoot) {
        $detectedNdk = Get-ChildItem -Path $ndkRoot -Directory -ErrorAction SilentlyContinue |
            Sort-Object Name -Descending |
            Select-Object -First 1 -ExpandProperty FullName
        if ($detectedNdk) {
            $env:ANDROID_NDK_HOME = $detectedNdk
            Write-Host "Using detected ANDROID_NDK_HOME: $env:ANDROID_NDK_HOME"
        }
    }
}

Write-Host "Building influence-android native libraries via cargo-ndk..."
cargo ndk `
    -t arm64-v8a `
    -t armeabi-v7a `
    -o android/app/src/main/jniLibs `
    build -p influence-android --release

if ($AssembleApk) {
    if ([string]::IsNullOrWhiteSpace($env:JAVA_HOME) -or -not (Test-Path (Join-Path $env:JAVA_HOME "bin\java.exe"))) {
        $jdkPatterns = @(
            "C:\Program Files\Android\Android Studio\jbr",
            "$env:LOCALAPPDATA\Programs\Android Studio\jbr",
            "C:\Program Files\Eclipse Adoptium\jdk-17*",
            "C:\Program Files\Eclipse Adoptium\jdk-*",
            "C:\Program Files\Java\jdk-17*",
            "C:\Program Files\Java\jdk-*",
            "C:\Program Files\Microsoft\jdk-17*",
            "C:\Program Files\Microsoft\jdk-*"
        )
        $detectedJavaHome = $jdkPatterns |
            ForEach-Object { Get-Item -Path $_ -ErrorAction SilentlyContinue } |
            Where-Object { Test-Path (Join-Path $_.FullName "bin\java.exe") } |
            Select-Object -First 1 -ExpandProperty FullName

        if ($detectedJavaHome) {
            $env:JAVA_HOME = $detectedJavaHome
            $env:PATH = (Join-Path $env:JAVA_HOME "bin") + ";" + $env:PATH
            Write-Host "Using detected JAVA_HOME: $env:JAVA_HOME"
        } elseif (-not (Get-Command java -ErrorAction SilentlyContinue)) {
            throw "JAVA_HOME is not set and no JDK was found. Install JDK 17 and set `$env:JAVA_HOME."
        }
    }

    if ([string]::IsNullOrWhiteSpace($env:ANDROID_HOME) -and -not (Test-Path "android/local.properties")) {
        throw "ANDROID_HOME is not set and android/local.properties was not found. Install Android SDK and set `$env:ANDROID_HOME."
    }

    Push-Location android
    try {
        if (Test-Path "gradlew.bat") {
            .\gradlew.bat assembleDebug
        } else {
            gradle assembleDebug
        }
    } finally {
        Pop-Location
    }
}

Write-Host "Done."

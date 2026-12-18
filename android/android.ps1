param([switch]$Release, [switch]$Instalar, [switch]$SomenteInstalar, [switch]$Preparar,
      [string]$Serial, [string]$Ferramentas = $env:PACIENCIA_ANDROID_HOME)
$ErrorActionPreference = 'Stop'
if (!$Ferramentas) { $Ferramentas = Join-Path $HOME 'Documents\Codex\Android' }
$sdk = [IO.Path]::GetFullPath($Ferramentas)
$out = Join-Path $PSScriptRoot 'target'
$profileDir = if ($Release) { 'release' } else { 'debug' }
$apk = if ($Release) { Join-Path $out 'Paciencia-Bevy-release.apk' } else { Join-Path $out 'Paciencia-Bevy.apk' }
$ndk = "$sdk\android-ndk-r29\toolchains\llvm\prebuilt\windows-x86_64\bin"
$java = "$sdk\jdk\bin"
$bt = "$sdk\build-tools"
$adb = "$sdk\platform-tools\adb.exe"
$repo = 'https://dl.google.com/android/repository'
function Invoke-Checked {
    $Program, $arguments = $args
    & $Program @arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program falhou ($LASTEXITCODE)" }
}
function Install-Archive($folder, $test, $url, $hash) {
    $dest = Join-Path $sdk $folder
    if (Test-Path -LiteralPath "$dest\$test") { return }
    if (Test-Path -LiteralPath $dest) { throw "Pasta incompleta em $dest. Escolha outra pasta com -Ferramentas." }
    $stage = Join-Path $sdk ([guid]::NewGuid().ToString())
    $zip = "$stage.zip"
    New-Item -ItemType Directory -Path $stage -Force | Out-Null
    Write-Host "Preparando $folder..."
    try {
        Invoke-Checked curl.exe --fail --location --retry 3 --output $zip $url
        if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $hash) {
            throw "SHA256 incorreto para $folder"
        }
        Invoke-Checked tar.exe -xf $zip -C $stage --strip-components 1
        if (!(Test-Path -LiteralPath "$stage\$test")) { throw "Pacote inesperado em $folder" }
        Move-Item -LiteralPath $stage -Destination $dest
    } finally {
        if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip }
    }
}
Push-Location $PSScriptRoot
try {
    Install-Archive platform-tools adb.exe "$repo/platform-tools_r37.0.3-win.zip" 89D108360A3BF2924D3BEA837239EDACCC22FD6FF5BEFD3787C4348A9FE4F09D
    if (!$SomenteInstalar) {
        if (!(Get-Command rustup.exe -ErrorAction SilentlyContinue)) { throw 'Instale o Rustup em https://rustup.rs e reabra o terminal.' }
        $toolchain = 'stable-x86_64-pc-windows-msvc'
        if (!(rustup.exe toolchain list | Where-Object { $_ -like "$toolchain*" })) {
            Invoke-Checked rustup.exe toolchain install $toolchain --profile minimal
        }
        Invoke-Checked rustup.exe target add aarch64-linux-android --toolchain $toolchain
        Install-Archive platform android.jar "$repo/platform-35_r02.zip" 0988CACAD01B38A18A47BAC14A0695F246BC76C1B06C0EEB8EB0DC825AB0C8E0
        Install-Archive build-tools aapt2.exe "$repo/build-tools_r35_windows.zip" 5753C679A1B90BCF6FBC9945A2CE39DFB9E74F1DF0831A1E1866AE5B594326F0
        Install-Archive jdk bin\java.exe 'https://aka.ms/download-jdk/microsoft-jdk-17.0.21.1-1-windows-x64.zip' 364901796B376C427B4A0FF1CAEBC7ED37C0B055D6A1846B2E2258FC3B166683
        Install-Archive android-ndk-r29 'toolchains\llvm\prebuilt\windows-x86_64\bin\clang.exe' "$repo/android-ndk-r29-windows.zip" 4F83A1A87EA0D33AE2B43812CE27B768BE949BC78ACF90B955134D19E3068F1C
        if ($Preparar) { Write-Host 'Ferramentas prontas.'; return }
        $env:JAVA_HOME = "$sdk\jdk"
        $env:CARGO_TARGET_DIR = $out
        $env:ANDROID_NDK_HOME = "$sdk\android-ndk-r29"
        $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = "$ndk\aarch64-linux-android28-clang.cmd"
        $env:CC_aarch64_linux_android = $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER
        $env:AR_aarch64_linux_android = "$ndk\llvm-ar.exe"
        $buildArgs = @('build', '--locked', '--lib', '--target', 'aarch64-linux-android', '-j', '6')
        if ($Release) { $buildArgs += '--release' }
        Invoke-Checked cargo.exe @buildArgs
        New-Item -ItemType Directory -Path "$out\lib\arm64-v8a" -Force | Out-Null
        Invoke-Checked "$ndk\llvm-strip.exe" --strip-unneeded "$out\aarch64-linux-android\$profileDir\libmesa_android.so" -o "$out\lib\arm64-v8a\libmesa_android.so"
        Invoke-Checked "$bt\aapt2.exe" compile --dir res -o "$out\res.zip"
        Invoke-Checked "$bt\aapt2.exe" link -I "$sdk\platform\android.jar" --manifest AndroidManifest.xml -o "$out\base.apk" "$out\res.zip"
        Invoke-Checked "$java\jar.exe" uf "$out\base.apk" -C $out lib
        Invoke-Checked "$bt\zipalign.exe" -f -P 16 4 "$out\base.apk" "$out\aligned.apk"
        $keyDir = Join-Path (Split-Path -Parent $PSScriptRoot) 'chaves'
        $key = Join-Path $keyDir 'debug.jks'
        if (!(Test-Path -LiteralPath $key)) {
            New-Item -ItemType Directory -Path $keyDir -Force | Out-Null
            if (Test-Path -LiteralPath "$sdk\debug.jks") {
                [IO.File]::Copy("$sdk\debug.jks", $key, $false)
            }
        }
        if (!(Test-Path -LiteralPath $key)) {
            Invoke-Checked "$java\keytool.exe" -genkeypair -keystore $key -storepass android -keypass android -alias teste -keyalg RSA -validity 10000 -dname 'CN=Paciencia Debug'
        }
        $signer = "$bt\lib\apksigner.jar"
        Invoke-Checked "$java\java.exe" -jar $signer sign --ks $key --ks-pass pass:android --v4-signing-enabled false --out $apk "$out\aligned.apk"
        Invoke-Checked "$java\java.exe" -jar $signer verify --verbose $apk
        Invoke-Checked "$bt\zipalign.exe" -c -P 16 4 $apk
        Write-Host "APK pronto em $apk"
    }
    if ($Instalar -or $SomenteInstalar) {
        if (!(Test-Path -LiteralPath $apk)) { throw 'Compile primeiro.' }
        $device = @('-P','5042','-d')
        if ($Serial) { $device = @('-P','5042','-s',$Serial) }
        Invoke-Checked $adb -P 5042 devices -l
        Invoke-Checked $adb @device get-state
        if ((& $adb @device shell getprop ro.product.cpu.abilist) -notmatch 'arm64-v8a') { throw 'Requer ARM64.' }
        if ([int](& $adb @device shell getprop ro.build.version.sdk) -lt 28) { throw 'Requer Android 9 ou superior.' }
        Invoke-Checked $adb @device install -r $apk
        Invoke-Checked $adb @device shell am start -W -n br.jardim.paciencia.bevy/android.app.NativeActivity
    }
} finally { Pop-Location }


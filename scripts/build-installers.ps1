<#
.SYNOPSIS
Builds the Windows launcher and, with a Phoenix APK, a patched and signed Android APK.

.EXAMPLE
.\scripts\build-installers.ps1
   # target\dist\windows\americium-windows-x86_64.exe

.EXAMPLE
.\scripts\build-installers.ps1 -Apk C:\phoenix\base.apk, C:\phoenix\config.arm64_v8a.apk
   # the same launcher, plus libphoenix.so and a merged, signed APK under dist\android

.EXAMPLE
.\scripts\build-installers.ps1 -Plugins -Apk C:\phoenix\*.apk
   # bundles plugins first and carries them inside the APK

.NOTES
The Windows launcher is phoenix-inject, which starts Discord with phoenix.dll and
downloads the loader itself. Android has no setup of its own: the APK is the
installer, produced by the patcher from Discord's own splits. Everything lands in
<repo>\dist unless -Out says otherwise.
#>
[CmdletBinding()]
param(
   [string]$Out = "",
   [switch]$NoWindows,
   [switch]$NoAndroid,
   [switch]$Plugins,
   [string[]]$Apk = @(),
   [string]$Ndk = "",
   [switch]$Unmerged,
   [string]$WasmOpt = "",
   [string]$Esbuild = ""
)

$ErrorActionPreference = "Stop"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Out = if ($Out) { [System.IO.Path]::GetFullPath($Out) } else { Join-Path $RepoRoot "dist" }

function Step($message) {
   Write-Host ""
   Write-Host "== $message" -ForegroundColor Cyan
}

function Find-Command($name, $hint) {
   $found = Get-Command $name -ErrorAction SilentlyContinue
   if (-not $found) { throw "$name not found; $hint" }
   return $found.Source
}

function Invoke-Cargo([string[]]$arguments) {
   & cargo @arguments
   if ($LASTEXITCODE -ne 0) { throw "cargo $($arguments -join ' ') failed with $LASTEXITCODE" }
}

# The CLI signs every APK itself, so no JDK or Android SDK build-tools are needed.
function Find-Ndk {
   $candidates = @()
   if ($Ndk) { $candidates += $Ndk }
   if ($env:ANDROID_NDK_ROOT) { $candidates += $env:ANDROID_NDK_ROOT }
   if ($env:ANDROID_NDK_HOME) { $candidates += $env:ANDROID_NDK_HOME }
   foreach ($sdk in @($env:ANDROID_SDK_ROOT, $env:ANDROID_HOME, (Join-Path $env:LOCALAPPDATA "Android\Sdk"))) {
      if (-not $sdk) { continue }
      $ndkDir = Join-Path $sdk "ndk"
      if (Test-Path $ndkDir) {
         $candidates += Get-ChildItem $ndkDir -Directory | Sort-Object Name -Descending | ForEach-Object { $_.FullName }
      }
   }
   foreach ($candidate in $candidates) {
      if ($candidate -and (Test-Path (Join-Path $candidate "toolchains\llvm"))) { return $candidate }
   }
   throw "no Android NDK found; pass -Ndk <dir> or set ANDROID_NDK_ROOT (the NDK ships in Android Studio's SDK Manager)"
}

function Get-HostTag {
   $tag = "windows-x86_64"
   if ($IsMacOS) { $tag = if ($env:PROCESSOR_ARCHITECTURE -eq "arm64") { "darwin-arm64" } else { "darwin-x86_64" } }
   elseif ($IsLinux) { $tag = "linux-x86_64" }
   return $tag
}

function Enable-Android {
   $ndk = Find-Ndk
   $hostTag = Get-HostTag
   $llvm = Join-Path $ndk "toolchains\llvm\prebuilt\$hostTag"
   if (-not (Test-Path $llvm)) { throw "the NDK has no $hostTag toolchain at $llvm" }

   $cargoNdk = Get-Command cargo-ndk -ErrorAction SilentlyContinue
   if (-not $cargoNdk) {
      & cargo ndk --version 2>&1 | Out-Null
      if ($LASTEXITCODE -ne 0) { throw "cargo-ndk not found; install it with: cargo install cargo-ndk" }
   }

   & rustup target add aarch64-linux-android
   if ($LASTEXITCODE -ne 0) { throw "rustup could not add aarch64-linux-android" }

   if (-not $env:LIBCLANG_PATH) { $env:LIBCLANG_PATH = Join-Path $llvm "bin" }
   $sysroot = Join-Path $llvm "sysroot"
   $clang = Get-ChildItem (Join-Path $llvm "lib\clang") -Directory | Sort-Object Name -Descending | Select-Object -First 1
   if (-not $clang) { throw "no lib\clang in $llvm" }
   # The variable name has hyphens, so it can only be set through the environment API here.
   $bindgen = "--target=aarch64-linux-android28 --sysroot=$sysroot -isystem $(Join-Path $clang.FullName 'include')"
   [Environment]::SetEnvironmentVariable("BINDGEN_EXTRA_CLANG_ARGS_aarch64-linux-android", $bindgen)
   return $ndk
}

function Copy-PluginBundles($to) {
   $bundles = Get-ChildItem (Join-Path $RepoRoot "web\plugins") -File | Where-Object { $_.Extension -in ".wasm", ".js" -and $_.Name -notlike "frida-*" }
   if (-not $bundles) { throw "no bundles in web\plugins; run node web/tools/bundle-plugins.ts" }
   New-Item -ItemType Directory -Force -Path $to | Out-Null
   $bundles | Copy-Item -Destination $to -Force
   Get-ChildItem (Join-Path $RepoRoot "web\plugins") -Filter "index.json" | Copy-Item -Destination $to -Force
   return $bundles
}

Push-Location $RepoRoot
try {
   if (-not $NoWindows) {
      Step "Windows launcher"
      Invoke-Cargo @("build", "--release", "-p", "phoenix-inject")
      $arch = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "aarch64" } else { "x86_64" }
      $windows = Join-Path $Out "windows"
      New-Item -ItemType Directory -Force -Path $windows | Out-Null
      $exe = Join-Path $windows "americium-windows-$arch.exe"
      Copy-Item (Join-Path $RepoRoot "target\release\phoenix-inject.exe") $exe -Force
      Write-Host "  $exe"
   }

   if ($Plugins) {
      Step "Plugins"
      Find-Command node "install Node.js" | Out-Null
      if (-not $WasmOpt) { $WasmOpt = $env:WASM_OPT }
      if (-not $WasmOpt) {
         $found = Get-Command wasm-opt -ErrorAction SilentlyContinue
         if ($found) { $WasmOpt = $found.Source }
      }
      if (-not $WasmOpt) { throw "wasm-opt not found; install Binaryen or pass -WasmOpt <path to wasm-opt>" }
      $env:WASM_OPT = $WasmOpt
      if ($Esbuild) { $env:ESBUILD = $Esbuild }
      & node web/tools/bundle-plugins.ts
      if ($LASTEXITCODE -ne 0) { throw "bundling plugins failed with $LASTEXITCODE" }
      Copy-PluginBundles (Join-Path $Out "plugins") | Out-Null
      Write-Host "  $(Join-Path $Out 'plugins')"
   }

   if (-not $NoAndroid) {
      Step "Android loader"
      Enable-Android | Out-Null
      # -P 28 is the API level phoenix.nu pins; --link-builtins lets the loader use the NDK's libc++.
      & cargo ndk -t arm64-v8a -P 28 --link-builtins build --release -p phoenix-loader
      if ($LASTEXITCODE -ne 0) { throw "building the loader failed with $LASTEXITCODE" }
      $android = Join-Path $Out "android"
      New-Item -ItemType Directory -Force -Path $android | Out-Null
      $loader = Join-Path $RepoRoot "target\aarch64-linux-android\release\libphoenix.so"
      if (-not (Test-Path $loader)) { throw "no loader at $loader" }
      $so = Join-Path $android "libphoenix.so"
      Copy-Item $loader $so -Force
      Write-Host "  $so"

      Step "Patcher"
      Invoke-Cargo @("build", "--release", "-p", "patcher")
      if ($Apk.Count -eq 0) {
         Write-Host "  no -Apk given, so no APK was patched."
         Write-Host "  Pass Discord's splits (base.apk plus the config.* splits) to get an installer."
      } else {
         $splits = $Apk | ForEach-Object { (Resolve-Path $_).Path }
         $plugins = @()
         if ($Plugins) {
            $plugins = Get-ChildItem (Join-Path $Out "plugins") -Filter *.wasm | ForEach-Object { $_.FullName }
         }
         $patcher = Join-Path $RepoRoot "target\release\patcher.exe"
         $patcherArgs = @("--out")
         if ($Unmerged) {
            $target = Join-Path $android "apk"
            New-Item -ItemType Directory -Force -Path $target | Out-Null
         } else {
            $target = Join-Path $android "americium-arm64.apk"
         }
         $patcherArgs += $target
         if (-not $Unmerged) { $patcherArgs += "--merge" }
         $patcherArgs += @("--loader", $so)
         foreach ($plugin in $plugins) { $patcherArgs += @("--plugin", $plugin) }
         $patcherArgs += $splits
         & $patcher @patcherArgs
         if ($LASTEXITCODE -ne 0) { throw "patching failed with $LASTEXITCODE" }
         Write-Host "  $target"
      }
   }

   Step "Done"
   Get-ChildItem $Out -Recurse -File | ForEach-Object {
      Write-Host ("  {0,10:N0}  {1}" -f $_.Length, $_.FullName.Substring($Out.Length + 1))
   }
} finally {
   Pop-Location
}

#requires -Version 7
[CmdletBinding()]
param(
    [string]$MakeNSIS
)

$ErrorActionPreference = 'Stop'
if (-not $IsWindows) { throw '请在 Windows x64 环境打包。' }
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    # Absolute source paths otherwise appear in panic messages inside the shipped executable.
    $savedFlags = $env:CARGO_ENCODED_RUSTFLAGS
    $flags = if ($savedFlags) { $savedFlags } elseif ($env:RUSTFLAGS) {
        ($env:RUSTFLAGS.Trim() -split '\s+') -join [char]31
    }
    $remap = @($flags, "--remap-path-prefix=$HOME=/user", "--remap-path-prefix=$root=/src") |
        Where-Object { $_ }
    try {
        $env:CARGO_ENCODED_RUSTFLAGS = $remap -join [char]31
        cargo build --release --locked --bin xg-asset-manager
        if ($LASTEXITCODE) { throw "cargo build 失败 ($LASTEXITCODE)" }
    } finally {
        $env:CARGO_ENCODED_RUSTFLAGS = $savedFlags
    }
    $metadata = cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json
    if ($LASTEXITCODE) { throw '无法读取 Cargo 元数据。' }
    $version = ($metadata.packages | Where-Object name -EQ 'xg-asset-manager').version
    $exe = Get-Item -LiteralPath (Join-Path $metadata.target_directory 'release/xg-asset-manager.exe')
    $contents = [Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes($exe.FullName))
    if ($contents.Contains($HOME) -or $contents.Contains($root) -or $contents -cmatch 'qk_[0-9A-Za-z]{32}') {
        throw '检测到未映射的本机路径或查询凭据，已停止打包。'
    }
    $contents = $null
    $info = $exe.VersionInfo
    if ($version -notmatch '^\d+\.\d+\.\d+$' -or $info.ProductVersion -ne $version -or
        $info.ProductName -ne 'XG素材管理' -or $info.InternalName -ne 'com.liuxiaogang.xgassets') {
        throw 'EXE 的应用标识、产品名称或版本与项目不符，请重新构建。'
    }
    $stream = $exe.OpenRead()
    try {
        $reader = [IO.BinaryReader]::new($stream)
        $stream.Position = 0x3c
        $stream.Position = $reader.ReadUInt32() + 4
        if ($reader.ReadUInt16() -ne 0x8664) { throw '仅打包 x64 应用。' }
    } finally {
        $stream.Dispose()
    }

    # Only package known release files. Never collect settings, media, test artifacts or local keys.
    $files = [ordered]@{ 'xg-asset-manager.exe' = $exe.FullName }
    & "$PSScriptRoot/notices.ps1"
    foreach ($path in 'LICENSE', 'README.md', 'assets/icon.png', 'assets/overview.png', 'THIRD-PARTY-NOTICES.txt',
             'docs/使用指南.md', 'docs/接口.md', 'docs/AI.md', 'docs/更新与诊断.md') {
        $files[$path] = (Get-Item -LiteralPath $path).FullName
    }
    $dist = (New-Item -ItemType Directory -Path (Join-Path $root "dist/$version") -Force).FullName
    $base = Join-Path $dist "xg-asset-manager-$version-windows-x64"
    if (-not $MakeNSIS) {
        $candidates = @(
            (Get-Command makensis.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source)
            "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
            "$env:ProgramFiles\NSIS\makensis.exe"
            "$env:LOCALAPPDATA\tauri\NSIS\makensis.exe"
        )
        $MakeNSIS = $candidates | Where-Object { $_ -and (Test-Path -LiteralPath $_) } |
            Select-Object -First 1
    }
    if (-not $MakeNSIS) {
        throw '找不到 NSIS 3。请指定 -MakeNSIS 路径。'
    }
    $setup = "$base-setup.exe"
    $install = foreach ($file in $files.GetEnumerator()) {
        $dir = Split-Path -Parent $file.Key
        if ($dir) { 'SetOutPath "$INSTDIR\' + $dir + '"' }
        else { 'SetOutPath "$INSTDIR"' }
        'File "' + $file.Value.Replace('$', '$$') + '"'
    }
    $uninstall = foreach ($name in $files.Keys) {
        if ($name -ne 'xg-asset-manager.exe') { 'Delete "$INSTDIR\' + $name.Replace('/', '\') + '"' }
    }
    $nsi = @'
Unicode true
RequestExecutionLevel user
Name "XG素材管理"
OutFile "@SETUP@"
InstallDir "$LOCALAPPDATA\Programs\com.liuxiaogang.xgassets"
SetCompressor /SOLID zlib
VIProductVersion "@VERSION@.0"
VIAddVersionKey "ProductName" "XG素材管理"
VIAddVersionKey "ProductVersion" "@VERSION@"
VIAddVersionKey "FileDescription" "XG素材管理 Setup"
VIAddVersionKey "FileVersion" "@VERSION@"
VIAddVersionKey "InternalName" "com.liuxiaogang.xgassets"
VIAddVersionKey "LegalCopyright" "Liu Xiaogang"
!define REGKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\com.liuxiaogang.xgassets"
!include "MUI2.nsh"
!define MUI_ICON "@ICON@"
!define MUI_UNICON "@ICON@"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "@LICENSE@"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\xg-asset-manager.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
LangString CloseApp ${LANG_ENGLISH} "Close XG素材管理 before uninstalling."
LangString CloseApp ${LANG_SIMPCHINESE} "请先退出 XG素材管理，再卸载。"

Section
    SetShellVarContext current
    SetOverwrite on
    AllowSkipFiles off
    @INSTALL@
    SetOutPath "$INSTDIR"
    WriteUninstaller "$INSTDIR\uninstall.exe"
    CreateShortcut "$SMPROGRAMS\XG素材管理.lnk" "$INSTDIR\xg-asset-manager.exe"
    WriteRegStr HKCU "${REGKEY}" "DisplayName" "XG素材管理"
    WriteRegStr HKCU "${REGKEY}" "DisplayVersion" "@VERSION@"
    WriteRegStr HKCU "${REGKEY}" "DisplayIcon" "$INSTDIR\xg-asset-manager.exe,0"
    WriteRegStr HKCU "${REGKEY}" "Publisher" "Liu Xiaogang"
    WriteRegStr HKCU "${REGKEY}" "URLInfoAbout" "https://www.liuxiaogang.com"
    WriteRegStr HKCU "${REGKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKCU "${REGKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${REGKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    ClearErrors
    Delete "$INSTDIR\xg-asset-manager.exe"
    IfErrors 0 +3
        MessageBox MB_ICONSTOP|MB_OK "$(CloseApp)" /SD IDOK
        Abort
    @UNINSTALL@
    Delete "$SMPROGRAMS\XG素材管理.lnk"
    Delete "$INSTDIR\uninstall.exe"
    RMDir "$INSTDIR\assets"
    RMDir "$INSTDIR\docs"
    RMDir "$INSTDIR"
    DeleteRegKey HKCU "${REGKEY}"
SectionEnd
'@
    $nsi = $nsi.Replace('@SETUP@', $setup.Replace('$', '$$')).Replace('@VERSION@', $version).
        Replace('@ICON@', (Join-Path $root 'assets/icon.ico').Replace('$', '$$')).
        Replace('@INSTALL@', ($install -join [Environment]::NewLine)).
        Replace('@UNINSTALL@', ($uninstall -join [Environment]::NewLine))
    $script = New-TemporaryFile
    $license = New-TemporaryFile
    try {
        Get-Content -Raw -Encoding utf8 -LiteralPath $files['LICENSE'] |
            Set-Content -LiteralPath $license.FullName -Encoding unicode
        $nsi = $nsi.Replace('@LICENSE@', $license.FullName.Replace('$', '$$'))
        Set-Content -LiteralPath $script.FullName -Value $nsi -Encoding utf8BOM
        & $MakeNSIS /V2 /NOCD $script.FullName
        if ($LASTEXITCODE) { throw "NSIS 打包失败 ($LASTEXITCODE)" }
    } finally {
        Remove-Item -LiteralPath $script.FullName, $license.FullName
    }
    $hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    $line = "$hash  $(Split-Path -Leaf $setup)"
    Set-Content -LiteralPath "$setup.sha256" -Encoding ascii -Value $line
    $line
} finally {
    Pop-Location
}

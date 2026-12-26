#requires -Version 7
# Run after resolving the release dependencies, before scripts/package.ps1.
[CmdletBinding()]
param(
    [switch]$MacOS,
    [string]$OutputFile = (Join-Path $PSScriptRoot '../THIRD-PARTY-NOTICES.txt')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$targets = if ($MacOS) { 'aarch64-apple-darwin', 'x86_64-apple-darwin' } else { 'x86_64-pc-windows-msvc' }
$platform = if ($MacOS) { 'macOS Universal' } else { 'Windows x64' }
$manifest = Join-Path $root 'Cargo.toml'
$allPackages = foreach ($target in $targets) {
    $metadata = cargo metadata --format-version 1 --locked --manifest-path $manifest --filter-platform $target |
        ConvertFrom-Json -Depth 128
    if ($LASTEXITCODE -or !$metadata.resolve.root) { throw "无法解析 $target 依赖清单。" }
    $metadata.packages | Where-Object source
}
$app = $metadata.packages | Where-Object id -EQ $metadata.resolve.root
$packages = @($allPackages | Sort-Object name, version -Culture en-US -Unique)
$sysroot = rustc --print sysroot
if ($LASTEXITCODE) { throw '无法获取 Rust 工具链目录。' }
$rustDocs = Join-Path $sysroot 'share/doc/rust'
$rustVersion = rustc --version
if ($LASTEXITCODE) { throw '无法获取 Rust 版本。' }

$lf = [string][char]10
$lines = [Collections.Generic.List[string]]::new()
$bodies = [Collections.Generic.List[string]]::new()
$numbers = [Collections.Generic.Dictionary[string,int]]::new([StringComparer]::Ordinal)

function Read-Notice([string]$Path) {
    $value = Get-Content -Raw -Encoding utf8 -LiteralPath $Path
    if (!$value -or $value.Contains([char]0) -or $value.Contains([char]0xfffd)) {
        throw "无效的许可文件 $Path"
    }
    return $value.Replace([string][char]13, '').TrimEnd()
}

function Add-Notice([string]$Label, [string]$Text) {
    if (!$Text) { throw "缺少许可文本 $Label" }
    if (!$numbers.ContainsKey($Text)) {
        $bodies.Add($Text)
        $numbers.Add($Text, $bodies.Count)
    }
    $lines.Add(('    [{0:D3}] {1}' -f $numbers[$Text], $Label))
}

function Get-CrateFolder([string]$Name) {
    $items = @($packages | Where-Object name -EQ $Name)
    if ($items.Count -ne 1) { throw "请核对 $Name 的版本与附带许可。" }
    return Split-Path -Parent $items[0].manifest_path
}

$phosphor = Get-CrateFolder 'egui-phosphor'
$fonts = Join-Path (Get-CrateFolder 'epaint_default_fonts') 'fonts'
$mit = Read-Notice "$phosphor/LICENSE-MIT"
$apache = Read-Notice "$phosphor/LICENSE-APACHE"
$boost = if (!$MacOS) { Read-Notice (Join-Path (Get-CrateFolder 'error-code') 'LICENSE') }
if (!$mit.Contains('Copyright (c) 2023 Romet Tagobert') -or ($boost -and !$boost.StartsWith('Boost Software License'))) {
    throw '上游授权文本已变化，请检查补充许可。'
}

$lines.Add("XG素材管理 $($app.version)  |  $platform  |  第三方许可 · Third-party notices")
$lines.Add("Target $($targets -join ', ')  /  $rustVersion")
$lines.Add("本文件列出 $platform 依赖及构建工具。方括号内的编号对应后文的许可原文。")
$lines.Add('This inventory includes build dependencies. Bracketed numbers refer to the texts below.')
$lines.Add('Source links point to the unmodified crate archives for the versions used in this build.')
$lines.Add('')
$lines.Add('Embedded typefaces and icons · 内嵌字体与图标')
$lines.Add('System fonts are loaded from the operating system and are not bundled.')
$lines.Add('Phosphor Icons · Regular   https://github.com/phosphor-icons/web/blob/master/LICENSE')
Add-Notice 'Phosphor.ttf' ($mit.Replace('Copyright (c) 2023 Romet Tagobert', 'Copyright (c) 2020-2021 Phosphor Icons'))
Add-Notice 'Hack-Regular.ttf' (Read-Notice "$fonts/Hack-Regular.txt")
Add-Notice 'emoji-icon-font.ttf' (Read-Notice "$fonts/emoji-icon-font-mit-license.txt")
Add-Notice 'NotoEmoji-Regular.ttf · Copyright 2013 Google Inc. All Rights Reserved.' (Read-Notice "$fonts/OFL.txt")
Add-Notice 'Ubuntu-Light.ttf · Copyright 2011 Canonical Ltd.' (Read-Notice "$fonts/UFL.txt")

$sqlite = Get-Content -Encoding utf8 -TotalCount 4 -LiteralPath (Join-Path (Get-CrateFolder 'libsqlite3-sys') 'sqlite3/sqlite3.c')
$sqliteVersion = [regex]::Match(($sqlite -join ' '), 'version (\d+\.\d+\.\d+)').Groups[1].Value
if (!$sqliteVersion) { throw '无法识别内嵌的 SQLite 版本。' }
$lines.Add('')
$lines.Add("SQLite $sqliteVersion · Public domain   https://www.sqlite.org/copyright.html")
$lines.Add('')
$lines.Add("Cargo packages · 依赖清单 ($($packages.Count))")
foreach ($package in $packages) {
    if ($package.source -ne 'registry+https://github.com/rust-lang/crates.io-index') {
        throw "请检查非 crates.io 来源 $($package.name)"
    }
    $name = $package.name
    $version = $package.version
    $dir = Split-Path -Parent $package.manifest_path
    $lines.Add('')
    $lines.Add("$name $version  ·  $($package.license)")
    $lines.Add("    https://static.crates.io/crates/$name/$name-$version.crate")
    if ($package.authors) { $lines.Add('    ' + ($package.authors -join ', ')) }
    $files = @(Get-ChildItem -LiteralPath $dir -File -Recurse |
        Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE|COPYRIGHT)' -and
            $_.FullName.Substring($dir.Length + 1) -notmatch '^tests[\\/]' } |
        Sort-Object FullName -Culture en-US)
    foreach ($file in $files) {
        $relative = [IO.Path]::GetRelativePath($dir, $file.FullName).Replace('\', '/')
        Add-Notice $relative (Read-Notice $file.FullName)
    }

    # Some published archives omit the shared license files from their upstream workspaces.
    if (!$files.Count) {
        if ($package.license -eq 'BSL-1.0') {
            Add-Notice 'Boost Software License 1.0' $boost
        } elseif ($package.license -eq 'MIT' -and $name -match '^(objc2(-.*)?|objc-sys|block2|dispatch)$') {
            $owners = if ($name -eq 'dispatch') { 'Steven Sheldon' } else { 'Steven Sheldon, Mads Marquart and the objc2 contributors' }
            Add-Notice "MIT · $($package.repository)" ($mit.Replace('Copyright (c) 2023 Romet Tagobert', "Copyright (c) $owners"))
        } elseif ($package.license -match 'Apache-2.0') {
            Add-Notice 'Apache License 2.0' $apache
            if ($package.repository -like 'https://github.com/emilk/egui*') {
                Add-Notice 'egui · https://github.com/emilk/egui/blob/0.33.3/LICENSE-MIT' ($mit.Replace(
                    'Copyright (c) 2023 Romet Tagobert', 'Copyright (c) 2018-2021 Emil Ernerfeldt <emil.ernerfeldt@gmail.com>'))
            }
        } else {
            throw "请补充 $name $version 的许可文件。"
        }
    }
    if ($name -eq 'khronos_api') {
        $gl = Read-Notice "$dir/api/xml/gl.xml"
        $egl = Read-Notice "$dir/api_egl/api/egl.xml"
        Add-Notice 'OpenGL Registry' ([regex]::Match($gl, '(?s)<comment>(.*?)-----').Groups[1].Value.Trim())
        Add-Notice 'EGL Registry' ([regex]::Match($egl, '(?s)<!--(.*?)-->').Groups[1].Value.Trim())
    }
}

$lines.Add('')
$lines.Add('License texts · 许可文本')
for ($i = 0; $i -lt $bodies.Count; $i++) {
    $lines.Add('')
    $lines.Add(('[{0:D3}] ' -f ($i + 1)) + ('-' * 70))
    $lines.Add($bodies[$i])
}
$lines.Add('')
$lines.Add('Rust standard library · Rust 标准库')
$standard = Read-Notice "$rustDocs/COPYRIGHT-library.html"
$plain = [Net.WebUtility]::HtmlDecode(($standard -replace '<[^>]+>', ''))
$lines.Add(($plain -replace '(\n[ \t]*){3,}', ($lf + $lf)).Trim())
[IO.File]::WriteAllText($outputFile, ($lines -join $lf) + $lf, [Text.UTF8Encoding]::new($false))
Write-Output "$outputFile · $($packages.Count) third-party crates · $($bodies.Count) distinct notices"

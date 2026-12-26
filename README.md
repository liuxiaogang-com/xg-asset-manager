<p align="center"><img src="assets/icon.png" width="88" height="88" alt="XG"></p>
<h1 align="center">XG素材管理</h1>
<p align="center">在一个窗口里查找、预览和整理不同硬盘上的图片、视频和音效。原件留在原来的位置。</p>
<p align="center">
  <a href="https://xg-asset-demo.inook.cc/"><b>在线演示</b></a>　·　
  <a href="https://go.xiaoui.cn/xg-assets-win-020"><b>下载 Windows 版 0.2.0</b></a>　·　
  <a href="docs/使用指南.md">使用指南</a>　·　
  <a href="LICENSE">使用许可</a>
</p>

![Windows 实机截图，跨库浏览三个素材库中的照片和视频](assets/overview.png)

**试试看**　在[在线演示](https://xg-asset-demo.inook.cc/)中搜索「日食」，把鼠标移到视频上横向滑动，按空格播放。可以试着改名或打标签，修改只保存在当前标签页。演示站使用独立样片，不连接你的个人素材库。

XG Asset Manager is a native Rust desktop app for finding, previewing and organizing local media. [Personal, non-commercial use is free](LICENSE). Organizations and commercial users need prior written permission.

## 从找素材到剪辑

1. **跨库查找**　按名称、标签、颜色和评分筛选，把常用条件保存为智能文件夹。多开窗口可以同时浏览不同的库。
2. **快速预览**　在缩略图上横移定位音视频，按空格在中间预览。图片可以并排对比。用 I、O 标记区间后导出片段，或把原件拖进剪辑软件。
3. **整理与共享**　可用本机规则、文字识别或自选模型生成建议，确认后再写入。按素材库授予网页和 Agent 访问权限。局域网使用明文 HTTP，请仅在可信网络中开启。
4. **保留原件**　标签、备注、收藏和评分存入本机 SQLite。索引无法替代素材备份，尤其是外接盘和网络盘。

[网页与 Agent](docs/接口.md) · [AI 整理](docs/AI.md) · [更新与诊断](docs/更新与诊断.md) · [版本记录](CHANGELOG.md)

浏览与整理的交互设计参考了 Eagle 的理念。
截图使用独立演示库，照片来自 [Unsplash](https://unsplash.com/license)，不随软件提供原图。

## 安装与平台

[下载 Windows x64 安装包 0.2.0](https://go.xiaoui.cn/xg-assets-win-020) · [Windows 发布清单](https://go.xiaoui.cn/xg-assets-win)

使用 `Get-FileHash` 核对整个下载压缩包的 SHA-256 与发布清单中的 `setup_sha256` 一致后，解压并运行安装程序。当前版本未使用受信任的发行者证书签名。

| 平台 | 安装方式与范围 |
| --- | --- |
| Windows x64 | 运行 `xg-asset-manager-<版本>-windows-x64-setup.exe`。安装到当前用户，卸载保留素材库。 |
| macOS | 测试用通用 `.pkg`，覆盖 Apple Silicon 与 Intel 架构。未做 Developer ID 签名或公证，系统可能阻止安装。 |

Windows 是当前主要平台。macOS 尚未提供 Windows 版的目录监听、原生文件拖出、剪贴板导入、本机 OCR 与内嵌音视频播放等完整能力。可选的 [FFmpeg](https://ffmpeg.org/download.html) 和 ffprobe 需自行安装。

## 从源码构建

使用稳定版 Rust，桌面界面由 eframe / egui 绘制。浏览器资源内嵌，无需 Node.js。开发时可以将 `XG_ASSETS_HOME` 设成空目录来隔离个人素材库。

### Windows

安装 MSVC C++ 构建工具、Windows SDK、Rust MSVC 工具链、PowerShell 7 和 NSIS 3。打包时需要 Rust 的 rust-docs 组件。

```powershell
pwsh -File scripts/package.ps1
```

安装程序与 SHA-256 校验文件位于 `dist/<版本>/`。仅做本地开发时可用 `cargo run --locked`。

### macOS

需要 Xcode 命令行工具、Rust、PowerShell 7 和 rust-docs。也可手动触发仓库里的 macOS installer 工作流。

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
bash scripts/package-macos.sh
```

## 许可与反馈

**个人非商业使用免费**，可以私下学习、修改。组织内部使用以及个人或组织的商业使用，均须事先取得书面授权。按许可分发修改版须附完整对应源码和构建说明。未经授权不得销售或收费托管。完整条件见 [LICENSE](LICENSE)。第三方依赖遵循各自的许可，安装包内附 `THIRD-PARTY-NOTICES.txt`。

报告问题时请注明系统、版本、操作步骤和预期结果。请勿公开真实素材、路径、访问令牌、诊断编号或完整日志。授权咨询和敏感问题请通过[刘晓刚的个人主页](https://www.liuxiaogang.com)联系。

[报告问题或提出建议](https://github.com/liuxiaogang-com/xg-asset-manager/issues/new/choose) · [参与开发](CONTRIBUTING.md) · [私下报告安全问题](SECURITY.md)

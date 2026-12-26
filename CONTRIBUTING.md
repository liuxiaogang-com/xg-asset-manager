# 参与 XG素材管理

请先阅读 [LICENSE](LICENSE)。个人可以在非商业范围内私下研究和修改，不要求公开私人改动。以组织名义参与或在组织内部试用前，请先取得书面授权。

## 报告问题

请提供系统版本、应用版本、复现步骤、预期和实际结果。媒体问题还需要格式、编码和是否安装 FFmpeg。请用可公开的测试文件复现，避免提交真实素材库、访问密钥或个人路径。安全问题请按 [SECURITY.md](SECURITY.md) 私下报告。

## 本地开发

构建依赖与命令见 [README](README.md)。建议为开发创建独立目录，避免改动日常使用的索引。

```powershell
$env:XG_ASSETS_HOME = Join-Path $PWD '.local/dev'
cargo check --locked
cargo run --locked
```

桌面交互在 `src/`。各功能模块位于 `crates/`。

| 模块 | 职责 |
| --- | --- |
| catalog | 索引、导入、元数据与多库查询 |
| media、platform | 媒体解码与导出、文件管理及系统交互 |
| assistant | 整理建议、OCR 与模型配置 |
| server、web | 库权限、HTTP、MCP 和网页资源 |
| delivery | 更新与经用户同意发送的诊断 |

修改后只运行与改动对应的测试。例如，修改发布清单解析时运行 `cargo test --manifest-path crates/delivery/Cargo.toml --lib`。不要使用正式诊断环境做测试。

## 提交改动

一个请求聚焦一个问题，说明做了什么、如何复现和如何验证。界面变更请附不含私人信息的截图。请确认你有权提交所包含的代码和资源，并注明新的第三方依赖与许可。涉及另行商业授权的贡献，将在合并前单独确认授权范围。

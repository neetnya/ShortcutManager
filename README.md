# 快捷方式管理器

轻量、便携的 Windows 快捷方式启动器，使用 **Rust + 原生 Win32 + Direct2D / DirectWrite** 构建，单文件零运行时依赖（~410 KB）。

## 主要功能

- **分组与自适应网格**：分组标签支持拖拽排序与双击重命名；卡片网格按窗口宽度自动排布列数，支持方向键导航、拖拽排序、`Ctrl`/`Shift` 多选与 `Ctrl+Z` 撤销。
- **拖拽导入与实时搜索**：直接拖入文件/文件夹即可导入（自动解析 `.lnk` 目标与参数）；`Ctrl+F` 快速搜索。
- **Fluent 浅色 / 深色主题**：主界面、设置页、路径编辑窗与 Windows 11 标题栏同步切换深浅主题。
- **常驻与唤起**：默认关闭进托盘、全局热键唤起（默认 `Alt+Q`）、单实例防多开、开机自启、打开后短暂置顶 4 秒 / 常驻置顶。
- **绿色便携**：`config.json` 与 `settings.json` 原子写入至程序同目录（不可写时回退 `%APPDATA%\ShortcutManager`），程序目录内路径自动存为相对路径。

## 常用快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Alt+Q` | 全局唤起窗口（可在设置中修改） |
| `Ctrl+F` | 聚焦搜索框 |
| `↑ ↓ ← →` / `Enter` | 切换选中 / 打开 |
| `F2` / `Delete` / `Ctrl+Z` | 重命名 / 移除 / 撤销移除 |
| `Ctrl+T` | 新建分组 |
| `Esc` / `Ctrl+W` | 清空搜索或最小化 |
| `Ctrl+Q` | 退出程序 |

## 构建与测试

```powershell
# 编译 Release 单文件（输出到 target\release\ShortcutManager.exe）
cargo build --release

# 运行单元测试
cargo test
```

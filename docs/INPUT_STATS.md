# 键鼠统计（Tai 内嵌分支）

这个分支在 Tai 自带的 Rust/Tauri 界面里增加「键鼠」页，不依赖 Echo、Electron 或外部服务。

- 分支：<https://github.com/NoclubOIRzXx/Tai/tree/feat/input-stats>
- 最近同步的上游：`v2.7.0`（`cbc71084f09151db7caad99c2731f23775e75ef2`）
- 实现：Win32 Raw Input → Rust 聚合 → SQLite（`Data/input.db`）→ Tauri 命令 → 原生的 Vue 页面。

## 功能

| 内容 | 统计方式 |
| --- | --- |
| 按键热力图 | 全尺寸键盘（含独立方向键、编辑键区与小键盘）；按 VK + 左右修饰键区分 |
| 快捷键排行 | 只统计常见组合键与功能键，单独按修饰键不计入 |
| 鼠标点击 | 左键、右键、中键、侧键（X1/X2）分别计数 |
| 滚轮 | 纵向、横向合计；高精度滚轮累计为格数 |
| 鼠标里程 | 按 Raw Input 的相对指针位移累计，是估算值，不是物理距离 |
| 时段 | 24 小时按键分布；周期可切换日 / 周 / 月 / 年 / 自定义 |

「概览」和「明细」等原有 Tai 页面不受影响。统计页沿用所选主题的卡片、文字、分割线和强调色；中文和英文随 Tai 的语言切换。极简和完整导航均保留「键鼠」入口。

## 隐私与数据

- **只记录次数和位移，不记录按键内容、输入字符、窗口标题、顺序或时间线。** 快捷键仅保存预先定义的组合名称和次数。
- 数据只保存在 `Data/input.db`，不联网、不上传；与上游的 `Data/data.db` 分开。上游不读取 `input.db`，因此换回官方版不会损坏它，但官方版不显示此页。
- 与 Tai 的屏幕使用记录相同，只有 Tai 正在运行时才能收到 Raw Input；不安装键盘钩子，不读取其他程序的输入。
- 修改 `input.db` 前请先关闭 Tai。保守做法是先复制整个 `Data` 目录。
- 页面只显示按键名称与次数；没有文本记录、导出网络功能或额外遥测。

## 直接使用构建产物

发行包里的 `bin/tai-app.exe` 是针对上游 `v2.7.0` 构建的完整程序（已嵌入前端），不是仅替换资源的补丁。中文安装步骤见发行包里的 `README.md`。关键原则：

1. 退出 Tai，备份 `Data`。
2. 保留 `Data/input.db`；只替换程序本体，不要删除数据目录。
3. 官方更新可能覆盖 `tai-app.exe`。若要保持此页，先关闭 Tai 的自动更新 / 不执行官方覆盖安装；需要新版时按下面流程同步上游后重建。

## 从源码构建

环境与上游 README 一致：Windows 10/11 x64、Rust（按 `rust/rust-toolchain.toml`）、Node.js 20.19+ 或 22.12+、MSVC 生成工具与 WebView2。

```powershell
git clone --branch feat/input-stats https://github.com/NoclubOIRzXx/Tai.git
Set-Location Tai

# 1. 类型检查并生成前端（结果在 rust/app/dist）
Push-Location rust/app
npm ci
npm run build
Pop-Location

# 2. 测试纯 Rust 核心
Push-Location rust
cargo test -p tai-core
cargo clippy --workspace
Pop-Location

# 3. 生成带内嵌前端的 release 程序：rust/target/release/tai-app.exe
Push-Location rust
cargo build --release -p tai-app --features tauri/custom-protocol
Pop-Location
```

也可以使用上游的 `npm run tauri build` 生成安装包。调试时设置 `TAI_ROOT` 指向单独目录，避免动到正在使用的数据：

```powershell
$env:TAI_ROOT = 'D:\tai-dev'
.\rust\target\release\tai-app.exe
```

## 上游发新版后怎么继续使用（维护者流程）

这是 **fork + 单功能提交**，不是运行时插件。Tai 更新后，旧的 `tai-app.exe` 不会自动获得这一页；需要把本分支的提交变基到新版本、解决少量整合点冲突并重新构建。功能本身是独立模块，绝大多数时候只会在接线处冲突。

```powershell
git remote add upstream https://github.com/woijfwefw/Tai.git   # 只需一次
git switch feat/input-stats
git fetch upstream --tags

# 在新 tag 上重放本分支的提交（把 v2.7.1 换成上游实际 tag）
git rebase v2.7.1
```

若冲突，保留上游新代码与新版本的语义，再把键鼠功能接回去。典型整合点：

| 位置 | 本分支的作用 |
| --- | --- |
| `rust/Cargo.toml`、`rust/crates/tai-core/Cargo.toml`、`src/lib.rs` | `windows-sys` 的 Raw Input 特性、导出 `input_capture` 和 `input_stats` |
| `rust/app/src-tauri/src/lib.rs` | 创建 `InputStore`、启动 `InputCollector`、退出时停止、注册 `input_summary` |
| `rust/app/src-tauri/src/commands.rs` | `input_summary(from, to)` 命令 |
| `rust/app/src/main.ts`、`routes.ts` 相关文件 | 公共路由 `/input`，完整/极简模式都可到达 |
| `TopBar.vue`、`simple/SideNav.vue`、`lib/api.ts` | 导航入口与命令类型 |
| `locales/*.json`、`scripts/i18n-allow.json` | 41 个 `input.*` 与 `nav.input` 文案；键盘键帽标签白名单 |

冲突解决后先让测试通过，再验证界面：

```powershell
node rust/scripts/check-i18n.mjs
Push-Location rust/app; npm ci; npm run build; Pop-Location
Push-Location rust; cargo test -p tai-core; cargo clippy --workspace; Pop-Location
cargo build --release -p tai-app --features tauri/custom-protocol
```

仓库里的 `rust/scripts/sync-input-stats.ps1` 可把上面流程串起来（需要 Git、Node、Cargo）：

```powershell
# 在功能分支的干净工作树中；v2.7.1 换成实际新 tag
.\rust\scripts\sync-input-stats.ps1 -Tag v2.7.1
```

脚本执行 `git rebase <tag>`、i18n 检查、前端类型检查/构建、核心测试、clippy 与 release 构建；成功后才 `git push --force-with-lease origin feat/input-stats`。如果重放冲突或任何检查失败，它会停止并保留当前状态供修复，不会推送。也可以不用脚本，按上面的命令手工完成同样的步骤。

不要直接复制整个 `overlay` 到新版本：它包含对接旧版接口的修改文件，只作为 `v2.7.0` 的参考/审计材料。正确的长期更新单位是本分支在旧上游之上的提交，而不是整棵源码树。

### 可以自动到什么程度

- **可以自动**：无冲突时的 Git 变基、i18n 检查、前端类型检查/构建、核心单测、Clippy 和 release 构建；同版本重新打包也已验证。
- **需要人工确认**：`sync-input-stats.ps1` 不代替 Windows 桌面的运行验证。重放升级后，仍应打开界面核对键鼠页，并按需要复核 Raw Input（真实系统输入、非仅单元测试）。本仓库交付的 v2.7.0 已完成这项人工验证。
- **仍需处理冲突**：Tai 是原生桌面程序，上游没有第三方页面/数据采集插件接口，Rust 命令注册和前端路由必须接线。如果新版本重构这些接口，就需要改少量适配代码，不能承诺零维护。
- **最省事的长期办法**：把这份实现合并进上游。上游接受后，后续官方安装包自然包含此页，不再需要覆盖更新。本分支采用上游 MIT 许可；在上游合并前，本分支与上述脚本承担维护。

## 验证记录

- 2026-12-24，基于上游 v2.7.0（`cbc71084f09151db7caad99c2731f23775e75ef2`）：`cargo test --release --offline -p tai-core` 通过 **472 passed / 0 failed / 7 ignored**；C# 兼容集成测试 **1 passed**；release 构建通过。
- `vue-tsc --noEmit`、`vite build`、`node rust/scripts/check-i18n.mjs` 通过。
- Windows 11 交互桌面实机：安装后的 2.7.0 完整界面启动成功，日志记录 `input statistics collector started`；从“键鼠”导航打开内嵌页，看到按键热力图（含小键盘与独立的方向/编辑区）、快捷键排行、点击构成和按键时段；在页面内切到“周”，日期范围与汇总从当日切换到本周并正常重绘，再切回“日”。
- 真实安装实例运行期间，用独立测试窗口调用 `SendInput` 注入带按下/抬起的 F24×2、小键盘 1×2、加号、减号，以及带修饰键状态的 Ctrl+C，并发送指针位移、左键点击和滚轮。核对 SQLite `input_minute`、`key_hour`、`shortcut_day` 后，按键次数、各键计数、快捷键 Ctrl+C 排行、点击次数、滚轮格数与鼠标里程均实际增长，界面也刷新出相应键帽和排行；说明不是仅有模拟数据的静态界面。注入只进入本机汇总计数，不读取或保存文本内容。

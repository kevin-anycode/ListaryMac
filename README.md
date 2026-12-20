<p align="center">
  <img src="./assets/readme/hero.svg" width="100%" alt="ListaryMac — 把 Listary 的极速搜索带到 macOS。按 ⌥Space 呼出，搜索文件、应用与命令；⌥G 快速切换文件对话框。">
</p>

**ListaryMac** 是一个用 Rust 编写的原生 macOS 文件搜索启动器：把 Windows 版 [Listary](https://www.listary.com/) 的键盘优先体验带到 macOS——随处呼出、边打边搜、模糊/缩写/拼音匹配、智能排序、过滤器、动作菜单、预览，以及招牌的 **Quick Switch**。

`macOS 12+` · `Rust 1.92+` · `MIT` · 菜单栏常驻（无 Dock 图标）· Apple Silicon 已验证

<p align="center">
  <img src="./docs/screenshots/preview.png" width="100%" alt="ListaryMac 搜索 orbit：左侧为结果列表，选中 Orbit Cover.png 后右侧预览面板显示图片缩略图、类型、修改时间与路径。">
</p>
<p align="center"><sub>真实界面：输入 <code>orbit</code> 即时筛选，选中 <code>Orbit Cover.png</code>，<code>⌥P</code> 打开预览。截图使用演示目录 <code>~/ListaryDemo</code>。</sub></p>

## 30 秒上手

### 安装并启动

```bash
./scripts/install.sh        # 构建 release、打包 ListaryMac.app 并安装到 /Applications
```

只想先跑起来：`cargo run --release`。只打包不安装：`./scripts/build_app.sh`，产物在 `dist/ListaryMac.app`。

`.app` 设置了 `LSUIElement=true`，只驻留菜单栏；`Esc` 只是隐藏窗口，退出请用菜单栏放大镜图标里的「退出 ListaryMac」。

### 第一次搜索

1. 在任意应用中按 **`⌥Space`**（Option+Space）呼出搜索框。
2. 输入 `report`、`doc: invoice`、`g rust async` 或 `opt`。
3. `↑` `↓` 选择，`↵` 打开，`⌥P` 预览，`⌃O` / `→` / `Tab` / 右键打开动作菜单。
4. 在任意「打开 / 存储」对话框中按 **`⌥G`**，输入文件夹名并回车，Quick Switch 会把对话框跳转到该文件夹。

> **Quick Switch 首次使用**：需要「辅助功能」权限。打开 `系统设置 → 隐私与安全性 → 辅助功能`，添加并勾选 `ListaryMac.app`，然后重新启动应用。设置 → 通用 中会显示授权状态并可一键打开系统设置。

### 常用快捷键

| 按键 | 作用 |
| --- | --- |
| `⌥Space` / `⌥G` | 全局呼出搜索 / Quick Switch（可在设置中更换预设） |
| `↑` `↓` / `⌃P` `⌃N` | 在结果或快速访问中移动选择 |
| `↵` | 打开所选项目，或执行网页搜索 / 命令 |
| `⌘↵` / `⌃↵` | 打开所选项目的所在文件夹 |
| `→`（光标在末尾）/ `⌃O` / `⌘O` / `Tab` | 打开动作菜单；`←` 或 `Esc` 返回 |
| `⌥P` | 开关预览面板 |
| `⌘D` / `⌘⇧C` | 收藏所选项目 / 复制完整路径 |
| `⌘,` / `Esc` | 打开设置 / 关闭动作菜单或隐藏窗口 |

完整快捷键表见 设置 → 关于。

## 为什么是 ListaryMac

- **键盘优先，呼之即来**：全局热键呼出无边框浮动面板，输入、选择、打开、预览、执行动作都可以不碰鼠标。
- **快，而且越用越顺手**：后台线程搜索 + 请求合并；140,477 条索引上常见查询约 10–21 ms。排序会综合精确度、词首缩写、拼音、路径、收藏夹以及你的打开次数和最近使用时间。
- **不只找文件，还能直接处理**：动作菜单支持打开所在文件夹、复制路径、复制/剪切/粘贴、移到废纸篓、收藏、在终端中打开，以及自定义动作。
- **Quick Switch**：在打开/存储对话框中按 `⌥G` 选择文件夹，自动激活原对话框应用并完成跳转。
- **原生 macOS 实现**：FSEvents 实时索引、bincode 磁盘缓存、LaunchAgent 登录启动、菜单栏模板图标、`CGEvent` 键鼠模拟、`egui` 自绘界面；单一二进制，无 Electron / WebView。

## 真实界面

| 欢迎页 / 快速访问 | Quick Switch |
| --- | --- |
| ![欢迎页：收藏夹与最近使用](docs/screenshots/welcome.png) | ![Quick Switch：选择要跳转的文件夹](docs/screenshots/quick-switch.png) |
| **动作菜单** | **过滤器设置** |
| ![动作菜单：打开、复制路径、复制、剪切、移到废纸篓、收藏等](docs/screenshots/actions.png) | ![过滤器设置：关键字、类型、扩展名、搜索范围](docs/screenshots/settings-filters.png) |

<details>
<summary><b>更多截图：设置界面</b></summary>
<br>

| 通用设置 | 命令设置 |
| --- | --- |
| ![通用设置：语言、启动、热键、权限](docs/screenshots/settings-general.png) | ![命令设置：自定义命令与内置命令](docs/screenshots/settings-commands.png) |
| **网络搜索** | **索引** |
| ![网络搜索：内置 16 个站点，可增删改](docs/screenshots/settings-web.png) | ![索引设置：根目录、排除规则、更新方式](docs/screenshots/settings-index.png) |

</details>

## 搜索语法与过滤器

| 示例 | 说明 |
| --- | --- |
| `report` | 名称、索引根以下的路径、扩展名任意匹配；支持缩写、模糊与拼音 |
| `"annual report"` | 引号内作为完整短语匹配 |
| `-draft` | 排除名称或路径包含 `draft` 的结果 |
| `*report*.pdf`、`a?c` | 通配符：`*` 任意长度，`?` 单个字符 |
| `folder: report`、`report folder:` | 只搜索文件夹（过滤器可放在任意位置） |
| `file: notes` | 只搜索普通文件（不含文件夹与应用） |
| `doc:` `pic:` `video:` `audio:` `code:` `archive:` `app:` | 按内置类型过滤；也可点击筛选条 |
| `ext:pdf;docx budget` | 只保留指定扩展名 |
| `proj/listary` | 包含 `/` 的词在「索引根目录以下」的相对路径中查找 |
| `sales 2025` | 多个词为 AND 关系：每个词都要命中名称或路径 |
| `wx` / `weixin` | 中文名称的拼音首字母 / 全拼 |

- **缩写**：`vnd` → `Visual Note Demo.md`，`lm` → `ListaryMac`。
- **模糊**：`serch` → `search.rs`。
- **路径规则**：只匹配索引根目录*以下*的文件夹，且子串必须从词边界开始；因此索引 `~` 后，`Users`、登录用户名不会让所有结果都命中 `rs` 这类短词。界面把主目录显示为 `~`。
- **自定义过滤器**：在 设置 → 过滤器 中可新建关键字、类型/扩展名、限定目录、附加关键词。例如 `dl:` + 范围 `~/Downloads` + 附加关键词 `项目A`。

## 网页搜索、命令与动作

<details open>
<summary><b>网页搜索与命令</b></summary>
<br>

**网页搜索**：输入 `g rust async` 回车，或点击顶部卡片，即可在默认浏览器打开搜索。内置 16 个站点：

`g` Google · `wiki` Wikipedia · `so` Stack Overflow · `bing` Bing · `b` 百度 · `gmail` · `twitter` · `youtube` · `maps` · `amazon` · `ebay` · `imdb` · `facebook` · `github` · `bilibili` · `zhihu`

在 设置 → 网络搜索 中可改关键字、双语标题与 URL 模板（`{query}` 会自动进行 URL 编码）。

**内置命令**（在搜索框输入 `关键字 参数`）：

| 关键字 | 行为 |
| --- | --- |
| `opt` | 打开 ListaryMac 设置 |
| `terminal` / `cmd` | 在「终端」中打开主目录 |
| `mkdir 名称` | 在主目录下创建文件夹（支持 `~`、子目录或绝对路径） |
| `touch 名称` | 在主目录下创建空文件并立即加入索引 |
| `hosts` | 用默认编辑器打开 `/etc/hosts` |
| `sleep` / `lock` | 让 Mac 睡眠 / 关闭显示器并锁定 |

**自定义命令**：程序（绝对路径或 PATH 中的名称）、参数、工作目录、静默、管理员运行（通过系统授权对话框）。占位符：`{query}`（关键字后的文本）、`{current_folder}`（搜索栏中为主目录）。参数先按 shell 规则切分，再替换占位符，因此带空格的查询也是单个参数。

</details>

<details>
<summary><b>动作菜单与预览</b></summary>
<br>

在结果上按 `→`（光标在末尾时）、`⌃O`、`⌘O`、`Tab` 或鼠标右键：

- **打开**、**打开所在文件夹**
- **复制路径**
- **复制 / 剪切 / 粘贴**：应用内文件剪贴板。复制同时会尝试把文件引用写入系统剪贴板（Finder 中可直接粘贴）；粘贴从不覆盖，重名自动变成 `名称 copy`、`名称 copy 2`；剪切的粘贴完成后源文件从索引与剪贴板移除。
- **移到废纸篓**：使用系统废纸篓，同时移出索引、收藏与历史。
- **添加到收藏夹 / 从收藏夹移除**
- **在终端中打开**
- **自定义动作**：占位符 `{action_path}`（所选项目）与 `{action_path:parent}`（父目录）。例如用 VS Code 编辑：程序 `/usr/bin/open`，参数 `-a "Visual Studio Code" "{action_path}"`。

**预览**（`⌥P` 或筛选条右侧「预览」）：图片缩略图（PNG / JPEG / GIF / WebP / BMP / ICO / TIFF；SVG 以文本展示）、文本与代码前 6000 字符、文件夹项目数、类型、完整修改时间、位置、完整路径、使用次数与最近使用时间。可在设置中设为默认打开。

</details>

## Quick Switch 如何工作

1. 在任意应用的「打开 / 存储」对话框中按 `⌥G`（或菜单栏图标 → 快速切换…）。
2. 面板只列出文件夹：收藏夹、最近使用的文件夹，或直接输入筛选。
3. 回车/双击后：面板隐藏 → 原对话框应用被激活 → 自动 `⌘⇧G` → 输入文件夹路径 → 回车。

键鼠模拟通过 `CGEventPostToPid` 直接投递给原对话框进程；原始应用 PID 在呼出面板前由 `lsappinfo` 捕获。目标应用没有标准文件对话框或辅助功能权限未授予时，面板底部会提示原因。

## 性能与架构

在本机（Apple Silicon，140,477 个索引条目，release 构建）用 `--search` 单次运行实测，数值随索引规模、查询和机器浮动：

| 查询 | 耗时 | 结果数（上限 300） |
| --- | ---: | ---: |
| `report` | ~10 ms | 300 |
| `rs` | ~19 ms | 300 |
| `css` | ~11 ms | 300 |
| `项目` | ~21 ms | 3 |
| `微信` | ~21 ms | 11 |
| `doc: report` | ~1.6 ms | 13 |
| `folder: proj` | ~1.7 ms | 300 |
| `cargo` | ~9 ms | 292 |

```text
输入查询 ──▶ 解析过滤器 / 网页 / 命令
                │
                ▼
      搜索线程（合并排队请求）
                │  读取 RwLock<Index>（内存条目）
                ▼
  匹配：精确 / 前缀 / 缩写 / 子串 / 拼音 / 模糊 / 路径
  过滤：类型、扩展名、范围、排除词
  排序：匹配分 + 收藏 + 使用次数 + 最近使用 + 目录深度
                │
                ▼
        结果列表 ──▶ 打开 / 预览 / 动作 / Quick Switch
```

**索引管线**：`WalkDir` 对每个根目录并行扫描（跳过隐藏目录、排除名、排除前缀；`.app` 记录为单个应用条目不深入包内部）→ bincode 缓存 → `notify`/FSEvents 实时增量（350 ms 静默合并；目录重扫子树，根目录自身变化只同步直接子项）→ 扫描完成 / 每 20 秒 / 退出时原子写回缓存。默认根目录为 `~` 与 `/Applications`，跳过 `~/Library`、`.git`、`node_modules`、`target` 等。

**主要优化**：条目预计算小写路径、拼音与词首缩写；ASCII 模糊匹配走纯字节路径与固定栈数组；路径匹配先 `contains` 快速拒绝再按 `/` 分段并做边界检查；只对通过过滤的条目计算使用记录/收藏加权；仅克隆前 `limit` 条结果。

<details>
<summary><b>代码结构</b></summary>
<br>

```text
src/
├── main.rs            入口：eframe 启动、--search CLI、--default-config、--make-icon
├── app.rs             ListaryApp 状态、事件循环、托盘/热键事件通道、动作执行、设置应用
│   ├── app/launcher_ui.rs  搜索栏、筛选条、结果、快速访问、动作菜单、预览、Web/命令卡片
│   └── app/settings_ui.rs  8 个设置分页
├── search.rs          匹配与打分引擎、高亮、通配符、ASCII 快速模糊路径
├── query.rs           查询解析：过滤器、引号、排除、网页/命令识别、URL 编码
├── index.rs           Index/SharedIndex/IndexHandle、并行扫描、排除规则、FSEvents、bincode
├── model.rs           FileEntry / EntryKind / Category、缩写与拼音、大小格式化
├── config.rs          AppConfig 及子配置、内置默认值、JSON 读写
├── usage.rs           使用统计与历史记录
├── actions.rs         打开/定位/终端、命令与自定义动作、文件剪贴板、废纸篓
├── macos.rs           CGEvent 键鼠注入、AXIsProcessTrusted、lsappinfo、剪贴板、LaunchAgent
├── theme.rs           配色、字体回退、自绘分类图标、托盘模板图标、应用图标
└── i18n.rs            中英双语与热键符号格式化
```

</details>

## 与 Windows 版 Listary 的边界

macOS 与 Windows 的系统模型不同，逐 API 的“完全复制”既不现实也不合适。ListaryMac 重建了核心工作流，并对平台差异做了明确取舍：

- **文件对话框集成**：只实现 Quick Switch（`⌥G` + 模拟 `⌘⇧G`/输入路径/回车，需要辅助功能权限）；不注入 Finder，也不会在切换到文件对话框时自动带入资源管理器当前目录。
- **索引技术**：并行扫描 + 缓存 + FSEvents，不是 NTFS MFT/USN；默认不扫描系统目录与 `~/Library`，网络共享可手动添加为根目录并配定时重扫。
- **搜索范围**：只索引文件名与路径元数据，不含 PDF / Office 全文检索；网页搜索直接打开默认浏览器，不展示实时联想。
- **交互差异**：未实现双击 `Ctrl` 呼出、Windows Shell 右键菜单、Windows 专属命令（`psh`、`shutdown`、`uninstall` 等）以及独立的「优先级」规则页（改用收藏夹加权、习惯加权与排除列表）。
- **平台**：Windows 10/11 vs macOS 12+；当前只在 Apple Silicon 上验证，x86_64 未单独测试。

<details>
<summary><b>完整功能对照表</b></summary>
<br>

| 主题 | Windows Listary | ListaryMac |
| --- | --- | --- |
| 呼出方式 | 双击 `Ctrl`、`Ctrl+Q` 等 | 全局热键 `⌥Space` / 可改预设；未实现双击修饰键检测 |
| 文件对话框集成 | 注入资源管理器/标准对话框、Quick Switch 列表、自动带入当前目录 | 仅 Quick Switch：`⌥G` 选择文件夹，模拟 `⌘⇧G` + 输入路径 + 回车；需要辅助功能权限；不注入 Finder |
| 索引技术 | NTFS MFT / USN Journal 极速索引整盘 | 并行 `WalkDir` 扫描 + bincode 缓存 + FSEvents 增量；默认不扫描系统目录与 `~/Library` |
| 搜索范围 | 整盘、网络驱动器、云盘 | 任意本地/挂载卷目录；网络共享可手动添加（取决于协议是否推送 FSEvents，可配定时重扫） |
| 全文搜索 | Listary Pro / Gety 提供 PDF/Office 全文检索 | 仅文件名与路径元数据，不含文件内容全文索引 |
| 右键菜单 | 完整 Windows Shell 上下文菜单 | 自绘动作菜单（打开、定位、复制/剪切/粘贴、废纸篓、收藏、终端、自定义动作） |
| 命令 | `cmd` `psh` `shutdown` `reboot` `uninstall` `connections` 等 | `opt` `terminal`/`cmd` `mkdir` `touch` `hosts` `sleep` `lock` + 自定义命令 |
| 网页搜索建议 | 部分引擎实时联想 | 打开浏览器搜索；未请求/展示实时联想 |
| 优先级 | 可为文件夹设置优先级/排除规则 | 收藏夹加权 + 习惯加权 + 排除列表；没有单独的「优先级」规则页 |
| 菜单 | 桌面/资源管理器双击空白或中键弹出收藏菜单 | 菜单栏图标菜单（含收藏夹与命令子菜单）；不劫持 Finder 桌面点击 |
| 动作/命令热键 | 每条命令/动作可绑定独立热键 | 搜索/快速切换两个全局热键可自定义；动作与命令通过关键字触发 |

</details>

## 设置与数据

| 分页 | 内容 |
| --- | --- |
| 通用 | 界面语言、登录时启动、默认预览、最大结果数、全局热键预设、辅助功能权限状态 |
| 过滤器 | 增删改过滤器：关键字、双语名称、类型、扩展名、搜索范围、附加关键词 |
| 命令 / 网络搜索 / 动作 | 增删改自定义命令、站点与动作；查看内置列表 |
| 索引 | 根目录、目录名/路径前缀排除、隐藏文件、FSEvents 实时更新、定时重扫、统计、重建、打开数据目录 |
| 收藏与菜单 | 收藏夹增删改与排序、清除历史记录 |
| 关于 | 快捷键表、搜索语法表、数据位置、致谢 |

设置修改后点击 **应用**（或 **完成** / `Esc`）生效：会校验关键字冲突（保留字、重复项）、重新注册热键（冲突时自动回滚到原热键）、按需重启索引/监视线程、重建菜单栏菜单、写入 `config.json` 并更新登录项。

默认数据目录：`~/Library/Application Support/ListaryMac/`（可用环境变量 `LISTARY_DATA_DIR` 覆盖）：

| 文件 | 说明 |
| --- | --- |
| `config.json` | 全部配置；损坏时备份为 `config.json.bak` 并回退默认值 |
| `index.bin` | bincode 索引缓存（约 38 MB / 14 万条），启动时立即加载，再在后台刷新 |
| `usage.json` | 使用次数、最近使用项目、最近文件夹 |

> 重置：退出程序后删除数据目录中的对应文件。旧版本缓存（`INDEX_VERSION` 不符）会被自动忽略并重建。

## 开发与验证

```bash
cargo test                  # 单元/集成测试：匹配、查询解析、索引扫描、FSEvents 增量、配置校验、图标渲染等
cargo clippy --all-targets  # 0 警告
cargo fmt --check
./scripts/build_app.sh      # 生成 dist/ListaryMac.app（AppIcon.icns、Info.plist、临时签名）
```

**环境要求**：macOS 12+、Xcode Command Line Tools、Rust 1.92+（在 Rust 1.100 上构建；本项目在 macOS 26 / Apple Silicon 上开发与验证）。

<details>
<summary><b>CLI 与内置截图/验证工具</b></summary>
<br>

| 命令 | 说明 |
| --- | --- |
| `listary-mac --search "doc: report"` | 读取磁盘索引并输出命中数、耗时与前 20 条路径，不启动 GUI |
| `listary-mac --default-config` | 打印默认 `config.json`，可作为手工编辑的起点 |
| `listary-mac --make-icon out.png` | 渲染 1024×1024 应用图标 |
| `listary-mac --background` | 被 LaunchAgent 使用；GUI 行为相同 |

程序读取两个环境变量，可把真实界面驱动到指定状态、通过 egui 帧缓冲截图后退出（不依赖屏幕录制权限；验证模式不会注册全局热键）：

```bash
LISTARY_DEMO=query:report LISTARY_SCREENSHOT=/tmp/search.png cargo run --release
```

支持的 `LISTARY_DEMO` 场景：`idle`、`query:<text>`、`preview:<text>`、`actions:<text>`、`quickswitch`、`hide_show`（隐藏 → 后台逻辑 → 重新显示）、`settings:<general|filters|commands|web|actions|index|favorites|about>`（`LISTARY_SELECT=<n>` 选择列表项）。

`docs/screenshots/` 中的图片由该工具配合演示目录 `~/ListaryDemo` 与演示配置生成，不包含个人文件或私有项目路径。

</details>

**排障**

- **热键无效**：可能与其他应用冲突。设置 → 通用 会显示注册错误；换一个预设组合后点「应用」。
- **Quick Switch 没有跳转**：确认目标窗口是标准打开/存储对话框、辅助功能权限已授权并重启过应用；左下角会显示权限状态。
- **索引为空或不全**：检查 设置 → 索引 的根目录与排除前缀；若根目录本身位于某个被排除前缀之下，程序会自动忽略那条排除规则。

## 许可与致谢

- [MIT License](LICENSE)。
- 灵感来自 [Listary](https://www.listary.com/)（Little Carved / Bopsoft）。本项目是独立的社区实现，与 Listary 官方无关，不包含其代码或商标资源。
- 主要依赖：`eframe/egui`、`tray-icon`/`muda`、`global-hotkey`、`notify`、`walkdir`、`pinyin`、`image`、`arboard`、`rfd`、`trash`、`bincode`、`parking_lot`、`chrono`。

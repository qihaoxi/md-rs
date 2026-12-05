# md-rs

一个用 Rust 写的终端 Markdown 阅读器：TUI 交互浏览，也支持一次性输出到 stdout。
除了常规 Markdown 排版和代码高亮，它还能在终端里显示**本地图片**，并把
**PlantUML / Mermaid** 代码块或图表文件链接渲染成终端文本图（默认）或图片嵌入正文。

```text
md-rs README.md                       # 打开单个文件
md-rs .                               # 打开目录并进入文件选择器
cat README.md | md-rs -               # 从 stdin 打开 TUI
md-rs https://example.com/README.md   # 直接读取远程 Markdown（需要 curl）
md-rs --image-diagrams README.md      # 图表改用图片显示（默认是终端文本图）
CLICOLOR_FORCE=1 md-rs --print README.md | less -R   # 彩色文本接分页器
md-rs --print README.md                              # 在 stdout 输出文本图
md-rs --html --toc README.md > README.html          # 导出独立 HTML（带目录）
md-rs --print --range 20:80 --line-numbers README.md # 只输出指定渲染行范围
md-rs --completions bash              # 生成 shell 补全
md-rs --man                           # 输出 man page
md-rs --cache-info                    # 查看图表/远程缓存占用
```

## 当前功能

- CommonMark + GFM：标题、段落、粗斜体、删除线、列表、任务列表、引用、表格、
  分隔线、脚注、行内代码、链接
- 代码块语法高亮（syntect）；默认按终端宽度换行以保留完整内容，
  `w` 切回截断模式，截断时用 `←/→` 横向滚动，`y` 复制选择或当前可见代码块
- 结构化文件查看（参考 `bat`）：`json` / `jsonc` / `yaml` / `yml` / `toml` /
  `ini` / `cfg` / `conf` / `xml` / `csv` / `log` 直接打开为语法高亮的源码视图，
  显示 `文件名 · 语言` 头部和行号；文件树与 `Ctrl-P` 可直接找到它们，
  `--print` / `--html` 同样生效；在 git 仓库中打开时会标记相对 HEAD 改动的行
  （gutter `│`，类似 `bat`），可用 `--style full|header|numbers|plain` 选择样式
- 终端内图片：
  - PNG / JPEG / GIF（动画 GIF 逐帧播放）/ WebP / BMP
  - SVG / SVGZ 用 `resvg` 栅格化（支持 viewBox、渐变、文字；文字使用系统字体）
  - kitty graphics、iTerm2 inline image、sixel
  - 不支持图形协议的终端自动退化为 Unicode halfblocks（本仓库的 tmux 实测路径）
  - 图片随正文滚动，可见区域裁剪由 `ratatui-image` 的 `SlicedImage` 处理
- 图表：
  - 默认渲染为终端文本图：`plantuml -tutxt`；`a` 或 `--image-diagrams` 切到图片
  - 文本图失败时自动回落到图片渲染，并在状态栏说明原因
  - ` ```plantuml ` / ` ```puml ` / 以 `@startuml` 开头的代码块 → PlantUML
  - ` ```mermaid ` → 内置 flowchart/graph 文本后端；无法文本化时回落到 `mmdc`
  - 单独成段的 `![alt](diagram.puml)` 按图表渲染（`.puml` / `.plantuml` / `.pu` / `.wsd`，
    `.mmd` / `.mermaid` 按 Mermaid），与代码块共享缓存、文本/图片切换和失败回退，
    alt 文本作为图注
  - 结果按内容哈希缓存在磁盘，滚动时不重复渲染
  - 渲染在后台线程执行，不阻塞 TUI
- 阅读体验：
  - 输入源：单个文件、目录（无参数等同当前目录）、stdin（`-`）和 http(s) URL
  - `Ctrl-P` 模糊快速打开当前目录树中的 Markdown/文本文件
  - `Ctrl-R` 只查看最近打开的文件（`Ctrl-P` 里最近文件也带 `★` 置顶）
  - 最近文件保存在 `$XDG_STATE_HOME/md-rs/recent`（可用 `MD_RS_STATE_DIR` 覆盖）；
    远程 URL 也会进入最近列表并显示 URL 而不是缓存文件名
  - 直接打开 http(s) 原始 Markdown URL；下载内容缓存到 `MD_RS_CACHE_DIR/remote/`，
    远程 URL 会写入会话，重启后仍按 URL 恢复标签
  - 每个文件记住滚动位置、TOC 选择、侧栏开关、展开目录、搜索和选择状态；
    会话状态保存在 `$XDG_STATE_HOME/md-rs/state.json`（版本 2，旧版本自动迁移）
  - 无参数启动会恢复上次文件、位置和布局；`md-rs .` 进入目录选择器
  - 多文档标签：顶部显示可点击的 tab bar，每个标签右侧有 `×` 关闭按钮，状态栏显示 `[i/n]`；
    `Ctrl-←` / `Ctrl-→` 切换，`Ctrl-T` 打开标签列表，`Ctrl-W` 关闭当前标签；
    拖拽标签可重排，标签溢出时右侧显示 `+N` 隐藏数量；`W` 关闭其它标签，
    `Ctrl-Alt-W` 关闭全部标签但保留当前阅读视图
  - 每个标签独立保存搜索查询和正文选择状态，切换回来时恢复
  - 书签：`m` 标记当前阅读位置，`B` 查看文内书签；`M` 收藏当前文件，`Ctrl-B` 查看文件书签；
    书签列表内 `/` 搜索（标签或路径）、`r` 重命名文内书签、`d` 删除
  - 从目录/无参数启动时，自动打开默认文档并直接弹出文件选择器
  - mdBook：在含 `book.toml` 的目录中自动识别，按 `SUMMARY.md` 顺序打开第一章；
    左侧文件树根为 `src`（或自定义 `[book] src`）；`Ctrl-P` 中章节按 SUMMARY 顺序并显示章节标题；
    `{` / `}` 跳到上一章/下一章；`{{#include}}`、`{{#rustdoc_include}}`、`{{#playground}}`
    支持 `:line:line` 和 `ANCHOR:` 区域，且拒绝读取 book 目录之外的文件
  - TXT 小说：识别独立的章节标题行（`第一章` / `第1章` / `1` / `1)` / `1.` / `一、` /
    `番外` / `楔子` / `尾声` 等），自动转成标题，
    生成 TOC；标题与正文同一行时会拆开，开头的“目　录”列表不会混入章节目录
  - 左右侧栏：左边是 Markdown 文件树，右边是当前文档 TOC；默认打开，可独立关闭
  - `j/k`、半页、整页、首尾跳转
  - `[` / `]` 跳转到上一个/下一个标题
  - `/` 增量搜索，`n` / `N` 上下一个匹配；匹配项在正文中高亮
  - 搜索框支持左右移动光标、Home/End/Delete；`F2` 大小写敏感、`F3` 全词匹配、
    `F4` 正则；`F5` 切换当前文件/整个文件树搜索
  - `Ctrl-F` 打开搜索结果面板；跨文件搜索优先调用 `rg`，没有 ripgrep 时回退内置扫描；
    结果按文件排序，可键盘/鼠标选择并跳到目标行
  - `o` 开关 TOC，`e` 开关文件树，`Tab` 在正文/文件树/TOC 间切换焦点
  - 数学公式：行内 `$...$` 和块级 `$$...$$`，常用 LaTeX 命令转 Unicode（`\alpha`、`\sum`、`\frac`、`\sqrt` 等）
  - 宽表格在 TUI 中保留完整列宽，`←/→` 横向滚动表格（代码块换行时也可用）
  - 代码块可显示语言标签；`ui.code_line_numbers = true` 可显示行号
  - `a` 在终端文本图和图片之间切换（默认文本图，文本渲染失败自动用图片）；
    Mermaid 文本模式内置简单的 flowchart ASCII 后端
  - 本地/远程图片和 GIF：远程图片通过 curl 缓存；GIF 逐帧播放；`=` / `-` 缩放，
    `Alt-H` / `Alt-L` 水平平移（图片宽度超过正文时）
  - 文件树顶部有 `..` / `../..` 两层父目录入口；`Enter` 或 `←` 可回退，`Backspace` 快速上一层
  - 文件树中 `Enter` 打开文件、`←/l` 折叠/展开目录；`/` 过滤文件名，`H` 显示/隐藏
    隐藏文件，`R` 手动刷新；默认遵循 `.gitignore`，符号链接默认跳过（可配置跟随）
  - TOC 支持折叠层级（`←/→`）、过滤（`/`）、深度切换（`z`：all/H3/H2）；
    当前标题在正文顶部吸顶显示
  - 正文滚动时右侧 TOC 会跟随当前章节高亮并自动展开当前分支
  - 链接：鼠标单击或按 `L` 打开链接列表；支持文内 `#anchor`、相对 Markdown 文件、
    绝对/相对本地文件和 http(s)/mailto；悬停链接时状态栏显示目标，`Y` 复制 URL；
    `Alt-←` / `Alt-→`（或 `Ctrl-O` / `Ctrl-N`）在浏览历史中前进后退
  - 键盘选择：`Shift` + 方向键/Home/End/PgUp/PgDn 扩展选择，`y` 或 `Ctrl-Y` 复制；
    没有选择时 `y` 复制当前可见代码块
  - 鼠标选择：拖拽后松开自动复制、双击选词、三击选行、`Shift+点击` 扩展选择；
    复制到系统剪贴板（`wl-copy` / `xclip` / `xsel` + OSC 52）
  - `Alt-Y` 复制当前章节（到下一个同级或更高级标题为止），`Ctrl-Alt-Y` 复制整篇文档；
    链接仍可用 `Y` 或链接列表复制 URL
  - 命令面板：`:` 打开，输入过滤命令，`Enter` 执行；无需记住按键也能运行常用操作
  - 可搜索帮助：`F1` / `?` / `h` 打开，输入关键字即可查找命令、按键和鼠标操作；
    面板中的按键提示来自当前 keymap（自定义后同步更新）
  - 底部常驻快捷键提示，会按文件树/TOC/选择状态变化
  - 终端标题显示当前文件；`Ctrl-Z` 挂起，`fg` 后自动恢复界面和鼠标/粘贴模式
  - TUI 支持 `NO_COLOR`（使用终端默认色和反显高亮）和 `theme = "auto"`
    （按 `COLORFGBG` / `TERM_BACKGROUND` 自动选择明暗）；bracketed paste 可直接粘贴到
    搜索、命令面板、快速打开、过滤和书签命名输入框
  - 鼠标单击左侧文件树可打开文件/进入目录，单击右侧 TOC 可跳转标题
  - 鼠标滚轮；`Esc` 清除选择
  - 正文左右有可拖拽的 `│` 分隔线：拖动调整正文宽度，双击分隔线恢复默认
  - 左侧文件树右边界、右侧 TOC 左边界也可拖动调整宽度（双击复位）
  - `r` 重新加载当前文件
  - 状态栏显示当前位置、进度、图片协议、后台渲染数量和当前焦点
  - TOML 配置：主题/代码主题、正文与侧栏宽度、侧栏默认开关、快捷键；配置错误会直接报错
  - 大文档：TUI 只绘制可见行（虚拟滚动）；`--print --range` 只布局到范围末尾，
    并用 `scripts/bench-layout.sh` 对比全量与范围布局耗时
- 标题层级不显示 Markdown 的 `#` 语法，而是用粗体、颜色、`━`/`─` 分隔线
  和空行表现层级（终端无法真正改变字号）
- CLI 模式：`--print` 输出带 ANSI 样式的文本；彩色输出默认带 OSC 8 超链接
  （`--no-hyperlinks` 关闭）；代码块默认完整换行；图表默认输出文本图，图片和
  `--image-diagrams` 下的图表显示为占位行（不依赖终端图形能力，适合管道、分页器、日志）
  - `--html` 导出独立 HTML（保留代码高亮/链接，可选 `--toc`）
  - `--toc` 在文本/HTML 输出前加入目录
  - `--line-numbers` 输出渲染行号
  - `--style full|header|numbers|plain` 选择源码视图样式（默认 `full`）
  - `--range START:END` 只输出指定 1-based 渲染行范围，并只布局到范围末尾

## 安装与运行

需要 Rust（edition 2024，至少 1.85；建议使用较新的 stable）：

```bash
cargo build --release
./target/release/md-rs examples/sample.md
```

直接运行示例：

```bash
cargo run -- examples/sample.md
```

### 图表渲染依赖

**PlantUML**（必需时才用）：

```bash
sudo apt install plantuml        # Debian/Ubuntu
```

可用 `MD_RS_PLANTUML` 指定可执行文件或 jar 路径。若没有显式设置，md-rs 会依次尝试：

1. `MD_RS_PLANTUML`
2. `MD_RS_PLANTUML_JAR`
3. 编译时内嵌的 `assets/plantuml.jar`（默认构建就是这一种，首次运行释放到
   `$XDG_CACHE_HOME/md-rs/tools/bundled-*.jar`）
4. `~/.cache/md-rs/tools/plantuml.jar`
5. PATH 里的 `plantuml`

`--doctor` 会显示最终使用的是哪一个以及版本。

### 单文件分发 / 内嵌 PlantUML

仓库自带 `assets/plantuml.jar`（PlantUML 1.2026.10），**默认构建会把它编译进二进制**。
这样换一台机器不需要再单独安装或下载 PlantUML，版本也和发布产物一致：

```bash
cargo build --release                       # 内嵌 jar（默认 feature）
cargo build --release --bin md-rs --no-default-features   # 约 12 MB，不内嵌
```

两个发布产物在 `Cargo.toml` 中声明为独立的 `[[bin]]` target，不再依赖 shell 脚本：

- `md-rs`：普通版；默认 feature 开启时内嵌 PlantUML，`--no-default-features` 时不内嵌
- `md-rs-bundled-plantuml`：打包用 target，始终要求 `bundled-plantuml` feature

```bash
# 内嵌仓库里的 assets/plantuml.jar（默认）
cargo build --release --bin md-rs-bundled-plantuml

# 换用别的 jar 或真正自包含的 native 可执行文件
MD_RS_BUNDLED_PLANTUML=/path/to/plantuml-1.2026.10.jar \
  cargo build --release --bin md-rs-bundled-plantuml
```

- jar 内嵌后单文件约 37 MB
- 首次运行时会把内嵌资源释放到
  `$XDG_CACHE_HOME/md-rs/tools/`（或 `MD_RS_CACHE_DIR/tools/`），之后复用
- 内嵌 jar 仍然依赖 Java；**jar 本身不能被 chmod +x 变成免 Java 的可执行文件**
- PlantUML 官方 `native-plantuml-linux-amd64` 不是自包含单文件：它是 ~122 MB 的
  glibc 动态可执行文件，还依赖同目录的 `libawt` / `libfreetype` / `libfontmanager`
  等 sidecar。它不能作为真正的 static-musl 单文件使用
- 替换 jar 只需更新 `assets/plantuml.jar` 后重新编译；运行时仍优先使用
  `MD_RS_PLANTUML` / `MD_RS_PLANTUML_JAR`，可用它们临时覆盖
- PlantUML 使用 GPL 等许可证，内嵌分发前请确认许可证合规；Mermaid/mmdc 也不会被这个
  feature 打包

如果不想增大主二进制，也可以把 `md-rs` 和 jar/native PlantUML 放进同一个
AppImage/压缩包/容器镜像，用 sidecar 方式分发。

### Linux amd64 static musl

```bash
rustup target add x86_64-unknown-linux-musl
sudo apt install musl-tools

# 静态 musl + 内嵌 assets/plantuml.jar（默认，仍需目标机有 Java）
cargo musl-bundled

# 静态 musl，外部 PlantUML（约 12 MB）
cargo musl
```

`cargo musl-bundled` 使用默认 feature 内嵌 `assets/plantuml.jar`；要换 jar 时按以下顺序
查找内嵌资产：

1. `MD_RS_BUNDLED_PLANTUML`
2. `MD_RS_PLANTUML_JAR`
3. 项目里的 `assets/plantuml.jar`（默认）、`plantuml.jar`、`plantuml-*.jar`、`tools/plantuml.jar`
4. `$MD_RS_CACHE_DIR/tools/plantuml.jar`
5. `~/.cache/md-rs/tools/plantuml.jar`

更新 `assets/plantuml.jar` 后重新编译即可；本机缓存已有 jar 时同样无需设置环境变量。

alias 展开后等价于：

```bash
cargo build --release --target x86_64-unknown-linux-musl --bin md-rs --no-default-features
cargo build --release --target x86_64-unknown-linux-musl --bin md-rs-bundled-plantuml
```

打包也是一个 Cargo target（`md-rs-dist`，alias 为 `cargo dist`），
负责复制产物、生成 `SHA256SUMS` 并同步 `dist/README.md` 的哈希块：

```bash
cargo musl
cargo musl-bundled
cargo dist
```

打包器默认从 `target/x86_64-unknown-linux-musl/release/` 读取（尊重 `CARGO_TARGET_DIR`），
可用 `cargo dist -- --target <triple> --dist <dir>` 覆盖目标和输出目录。

本次构建产物在 `dist/`（已加入 `.gitignore`，不会误提交）：

- `md-rs-x86_64-unknown-linux-musl`：约 12 MB，`static-pie`，无 glibc 依赖，包含链接历史、
  代码块换行/复制和侧栏鼠标单击
- `md-rs-x86_64-unknown-linux-musl-bundled-plantuml`：约 38 MB，静态 md-rs + 内嵌 jar；
  PlantUML 仍需 Java
- 两个二进制都已在 Alpine 容器中验证可运行；SHA256 和详细说明见 `dist/README.md`

在 Alpine 上使用内嵌 jar 版：

```bash
apk add openjdk17-jre font-dejavu
```

Mermaid/mmdc、剪贴板工具（`xclip`/`xsel`/`wl-copy`）和 SVG 字体仍是外部依赖；
没有它们时正文/图片/TUI 仍可用，图表或复制会给出提示。

**Mermaid**（可选）：

```bash
npm install -g @mermaid-js/mermaid-cli
```

或使用自定义命令模板（支持 `{input}` / `{output}` 占位符）：

```bash
export MD_RS_MERMAID_CMD='mmdc -i {input} -o {output} -b transparent -q'
```

如果只装了 `npx`，可以显式允许首次下载：

```bash
export MD_RS_MERMAID_NPX=1
```

未安装 Mermaid 渲染器不会影响阅读，文档中会显示明确的错误信息，状态栏也会提示。
PlantUML 渲染参数可以通过 `MD_RS_PLANTUML_ARGS` 追加；它会参与缓存键计算。

PlantUML 用 `plantuml -tutxt` / `-ttxt` 生成终端文本图，这是默认渲染方式；
按 `a` 或在启动时使用 `--image-diagrams` 可以切到图片。文本图会随正文一起参与
搜索、滚动，并缓存到磁盘。文本后端画不了某些图时会自动回落到图片。

全局切到图片后，也可以只让某个 fence 用文本图：

````markdown
```plantuml ascii
@startuml
Alice -> Bob: hello
@enduml
```
````

图表也可以直接写成图片链接，单独成段时会读取源文件并按同样的规则渲染：

````markdown
![sequence diagram](assets/sample.puml)
````

支持 `.puml` / `.plantuml` / `.pu` / `.wsd`（PlantUML）和 `.mmd` / `.mermaid`
（Mermaid）；`![...]` 里的 alt 会作为图注显示。文件不存在或读不到时仍按普通图片
链接报错，不会静默消失。

` ```plantuml-text ` / ` ```puml ascii ` 也支持。这个标记不依赖全局 `a` /
`--image-diagrams` 状态；只有 `--no-images --image-diagrams` 同时出现时才会被禁用。
文本图默认用 Unicode（`-tutxt`）；设置 `MD_RS_PLANTUML_TEXT=ascii` 可强制纯 ASCII。
Mermaid 优先使用内置文本后端，不支持的图种会自动回落到 `mmdc` 图片。
文本图比正文宽时会被截断（标题会标注 `truncated`），可关闭侧栏或加大终端宽度。
PlantUML 文本后端画不了某些图（例如 `partition` 里的 `fork` 活动图会报
`height=0.0`）时，md-rs 会自动改用图片显示，并在状态栏说明切换原因；错误信息会带上
真实报错和图表类型（如 `@startsdl`），不再只说“不支持该图类型”。

如果文本图报 `IllegalStateException ... AbstractGraphviz`，通常是 `GRAPHVIZ_DOT`
指向了不存在或不可执行的 `dot`：class/component 等图需要 Graphviz 布局，而 PNG
渲染仍能成功，所以容易误判。新版会自动忽略无效的 `GRAPHVIZ_DOT`，并在失败时用
PlantUML 内置布局（`!pragma layout smetana`）重试；也可以手动 `unset GRAPHVIZ_DOT`
或安装 `graphviz`。

## 终端图片协议

启动时会通过 `ratatui-image` 查询终端能力（kitty / iTerm2 / sixel / font size），
查询失败时退化为 halfblocks。可以手动指定：

```bash
md-rs --image-protocol kitty README.md
md-rs --image-protocol sixel README.md
md-rs --image-protocol halfblocks README.md
md-rs --no-images README.md      # 完全关闭图片/图表
```

`--doctor` 会打印探测结果、字体像素尺寸、PlantUML / mmdc / npx 是否存在、
PNG 与**文本图**各试渲染一张的结果、Java 版本、locale、Graphviz 状态、
curl / git / rg / 字体（含 CJK）/ `JAVA_TOOL_OPTIONS` 等环境变量、
Mermaid 试渲染结果，以及图表缓存目录。排查“文本图失败但图片正常”时先看
`plantuml text:` 和 `graphviz:`；排查 Mermaid 时看 `mermaid render:`。

## 快捷键

| 按键 | 行为 |
| --- | --- |
| `q` / `Esc` | 退出 |
| `j` / `k` / ↓ / ↑ | 上下一行 |
| `d` / `u` / Ctrl-D / Ctrl-U | 半页 |
| `Space` / `b` / PgDn / PgUp | 整页 |
| `g` / `G` / Home / End | 顶部 / 底部 |
| `[` / `]` | 上一个 / 下一个标题 |
| `{` / `}` | 上一个 / 下一个 mdBook 章节 |
| `/` | 搜索 |
| 搜索框内 `←` / `→` / Home / End / Delete | 编辑查询 |
| 搜索框内 `F2` / `F3` / `F4` | 大小写 / 全词 / 正则 |
| 搜索框内 `F5` | 当前文件 / 整个文件树搜索 |
| 任意输入框内粘贴 | 使用终端 bracketed paste，不会把换行当成 Enter |
| `Ctrl-F` | 搜索结果面板 |
| 结果面板内 `j/k`、`Enter` | 选择、跳转 |
| `n` / `N` | 下一个 / 上一个匹配 |
| `e` | 开关左侧文件树 |
| `o` | 开关右侧 TOC |
| `a` | PlantUML 图片 / 文本图切换 |
| `T` | 暗色 / 亮色主题切换（命令面板可直达 `Theme: dark` / `Theme: light`） |
| `Ctrl-P` | 模糊快速打开文件 |
| `Ctrl-R` | 最近打开的文件 |
| `Ctrl-←` / `Ctrl-→` | 上一个 / 下一个标签 |
| `Ctrl-T` | 打开标签列表 |
| `Ctrl-W` | 关闭当前标签 |
| `W` | 关闭其它标签 |
| `Ctrl-Alt-W` | 关闭全部标签（保留当前阅读视图） |
| 鼠标单击顶部标签 | 切换标签 |
| 鼠标拖拽顶部标签 | 重排标签 |
| 鼠标单击标签右侧 `×` | 关闭该标签 |
| 标签栏右侧 `+N` | 当前有 N 个标签因宽度不足被隐藏 |
| `m` / `B` | 添加/删除当前位置书签 / 查看文内书签 |
| `M` / `Ctrl-B` | 收藏/取消当前文件 / 查看文件书签 |
| 书签列表内 `/` | 按标签文本或文件路径搜索 |
| 书签列表内 `r` | 重命名当前文内书签 |
| 书签列表内 `d` / `Delete` | 删除当前书签 |
| `L` | 链接列表（`j/k` 选择，`Enter` 打开，`y` 复制 URL） |
| `Alt-←` / `Alt-→` 或 `Ctrl-O` / `Ctrl-N` | 后退 / 前进（链接、文件和锚点跳转历史） |
| `Shift` + 方向键/Home/End/PgUp/PgDn | 键盘扩展选择（正文焦点） |
| `y` / `Ctrl-Y` | 复制选择；无选择时 `y` 复制当前可见代码块 |
| `Alt-Y` | 复制当前章节 |
| `Ctrl-Alt-Y` | 复制整篇文档 |
| `w` | 代码块换行 / 截断切换 |
| `←` / `→` | 横向滚动代码块/宽表格（正文焦点） |
| `=` / `-` | 放大 / 缩小图片 |
| `Alt-H` / `Alt-L` | 图片水平平移 |
| `Tab` / `Shift-Tab` | 在正文、文件树、TOC 间切换焦点 |
| 文件树内 `j/k`、`←/l`、`Enter` | 选择、折叠/展开、打开 |
| 文件树内 `/` | 过滤文件 |
| `H` / `R` | 显示/隐藏隐藏文件 / 刷新文件树 |
| `:` | 命令面板（输入过滤，`Enter` 执行） |
| `F1` / `?` / `h` | 可搜索帮助（输入过滤，`Enter` 执行命令） |
| 命令面板/帮助内 `↑` / `↓`、`PgUp` / `PgDn`、滚轮 | 滚动选择命令 |
| 命令面板/帮助内 `Home` / `End` | 跳到首项 / 末项 |
| 命令面板/帮助内 `Ctrl-U` | 清空过滤词 |
| 命令面板/帮助内 `Esc` | 关闭 |
| 文件树内 `Backspace` | 回到上一层目录（树顶还有 `..` / `../..`） |
| TOC 内 `j/k`、`Enter` | 选择 / 跳转 |
| TOC 内 `←` / `→` | 折叠 / 展开层级 |
| TOC 内 `/` | 过滤标题（`Esc` 清除） |
| TOC 内 `z` | 切换深度 all / H3 / H2 |
| 鼠标拖拽 | 选择正文，松开自动复制；`Esc` 清除选择 |
| 鼠标双击 / 三击 | 选择当前词 / 当前行，松开自动复制 |
| `Shift` + 鼠标点击 | 从已有选择锚点扩展到点击位置 |
| 鼠标单击链接 | 打开链接（文内锚点、Markdown 文件或外部 URL） |
| 鼠标悬停链接 | 状态栏显示目标；`Y` 复制 URL |
| 鼠标单击侧栏 | 文件树打开文件/目录，TOC 跳转标题 |
| 鼠标拖拽正文左右 `│` | 调整正文宽度（双击复位） |
| 鼠标拖拽文件树右边界 / TOC 左边界 | 调整侧栏宽度（双击复位） |
| `Esc` | 清除选择 / 回到正文 / 清除搜索（再按退出） |
| `Ctrl-Z` | 挂起程序，`fg` 恢复并重绘 |
| `r` | 重新加载文件 |

## 环境变量

| 变量 | 作用 |
| --- | --- |
| `MD_RS_PLANTUML` | PlantUML 可执行文件或 `.jar` 路径；优先于自动探测 |
| `MD_RS_PLANTUML_JAR` | 指定 PlantUML jar；未设置时优先用编译期内嵌的 `assets/plantuml.jar` |
| `MD_RS_PLANTUML_ARGS` | 追加给 PlantUML 的参数，例如 `-charset UTF-8 -DPLANTUML_LIMIT_SIZE=8192` |
| `MD_RS_PLANTUML_TEXT` | PlantUML 文本图模式：`unicode`（默认，`-tutxt`）或 `ascii`（`-ttxt`） |
| `MD_RS_MERMAID_CMD` | Mermaid 命令模板，使用 `{input}` / `{output}` |
| `MD_RS_MERMAID_NPX` | 非空时允许通过 `npx -y @mermaid-js/mermaid-cli` 渲染 |
| `MD_RS_CACHE_DIR` | 图表和远程文档缓存根目录，默认 `$XDG_CACHE_HOME/md-rs` |
| `MD_RS_STATE_DIR` | 最近文件/会话状态目录，默认 `$XDG_STATE_HOME/md-rs` |
| `MD_RS_CONFIG` | 配置文件路径，默认 `$XDG_CONFIG_HOME/md-rs/config.toml` |
| `NO_COLOR` | TUI 使用终端默认色/反显高亮；`--print` 关闭 ANSI 颜色 |
| `CLICOLOR_FORCE` | `--print` 强制 ANSI 颜色（以及由此启用的 OSC 8 链接） |
| `COLORFGBG` / `TERM_BACKGROUND` | `theme = "auto"` 时判断明暗背景（例如 `15;0` 为暗色） |

图表缓存示例：

```text
~/.cache/md-rs/diagrams/plantuml-59c655b7e09bc8f2ca9d53d0.png
```

缓存键 = `sha256("md-rs-diagram-v1" + kind + source)`；修改图表源码后会生成新文件。
目前不按 PlantUML / Mermaid 版本失效缓存，升级渲染器后可按需清空该目录。

## 缓存管理

图表和远程 Markdown 缓存在 `$XDG_CACHE_HOME/md-rs/{diagrams,remote}`（可用
`MD_RS_CACHE_DIR` 覆盖）。默认上限 512 MiB、保留 30 天；启动时自动清理过期/超限文件，
`MD_RS_NO_CACHE_PRUNE=1` 可关闭。

```text
md-rs --cache-info                 # 查看文件数和占用
md-rs --clean-cache                # 立即按默认上限清理
md-rs --clean-cache --cache-max-mb 128 --cache-max-age-days 7
```

`tools/` 下的 PlantUML jar 不属于清理范围。

## Shell 补全与 man page

```bash
md-rs --completions bash > ~/.local/share/bash-completion/completions/md-rs
md-rs --completions zsh  > ~/.zfunc/_md-rs
md-rs --man | man -l -
```

## 配置

默认读取 `$XDG_CONFIG_HOME/md-rs/config.toml`，也可以用 `--config FILE` 或
`MD_RS_CONFIG=FILE` 覆盖。完整示例见 `examples/config.toml`。

```toml
[ui]
theme = "dark"              # dark / light / auto；--theme 优先
code_theme = "base16-ocean.dark"
code_labels = true
code_line_numbers = false
source_style = "full"       # full / header / numbers / plain（源码视图）
max_content_width = 110       # 仅 TOC 展开时限制正文宽度；隐藏 TOC 后使用整行宽度
explorer_width = 26         # 可选；默认按终端宽度比例
toc_width = 30
explorer_open = true        # 无每文件状态时的默认值
toc_open = true
toc_max_level = 0           # 0=全部，2/3=只显示到 H2/H3
sticky_heading = true       # 当前标题吸顶
show_hidden = false         # 文件树默认是否显示隐藏文件
respect_gitignore = true    # 文件树/快速打开是否遵循 .gitignore
follow_symlinks = false     # 是否跟随符号链接
print_width = 100           # --print 的默认宽度

[theme]
accent = "#88c0d0"
link = "#8fbcbb"
code_bg = "#272d38"

[keys]
quit = ["q"]
help = ["f1", "?", "h"]
quick_open = ["ctrl+p"]
back = ["alt+left", "ctrl+o"]
forward = ["alt+right", "ctrl+n"]
copy_selection = ["ctrl+y"]
copy_section = ["alt+y"]
copy_document = ["ctrl+alt+y"]
next_chapter = ["}"]
prev_chapter = ["{"]
```

- 颜色支持 `#rrggbb`、`#rgb` 和常用颜色名（`red`、`lightblue` 等）
- `theme = "auto"` 读取 `COLORFGBG` / `TERM_BACKGROUND`，无法判断时回退 dark；
  运行中用 `T` 或命令面板切换明暗，`[theme]` 覆盖和 `NO_COLOR` 依然生效
- `NO_COLOR` 设置后 TUI 和 `--print` 都使用无颜色输出（TUI 仍保留粗体/下划线/反显）
- `code_theme` 使用 syntect 内置主题名；未知主题会报错
- `code_labels` 默认显示代码块语言标签；`code_line_numbers` 默认关闭
- 隐藏 TOC 后正文不再受 `max_content_width` 限制，宽表格会尽量占满终端宽度，
  只有仍超过终端时才需要 `←/→` 滚动
- `source_style` 控制 JSON/YAML/TOML 等源码视图：`full`=头部+行号，`header`=仅头部，
  `numbers`=仅行号，`plain`=都不显示；`--style` 优先级更高
- 自定义键位时可用 `prev_chapter` / `next_chapter` 覆盖章节切换；
  `toggle_theme` / `theme_dark` / `theme_light` 可改主题切换键
- 图表默认使用终端文本图（`--ascii-diagrams` 仍可显式指定）；`a` 或 `--image-diagrams`
  切到图片。文本图同时支持 PlantUML 和 Mermaid，Mermaid 文本模式覆盖 flowchart/graph，
  其它图类型会自动回落到图片
- `[keys]` 会替换对应 action 的默认键位，也可以接管其他 action 的键
- 支持的 action：

```text
quit help command_palette search search_next search_prev search_results
toggle_explorer toggle_toc toggle_ascii reload links copy_code
toc_depth toggle_hidden refresh_tree
select_left select_right select_up select_down select_home select_end
select_page_up select_page_down copy_selection copy_section copy_document
copy_hovered_link toggle_code_wrap quick_open recent_files
tab_list close_tab close_other_tabs close_all_tabs next_tab prev_tab file_bookmarks
document_bookmark document_bookmarks file_bookmark back forward
focus_next focus_prev cancel move_down move_up half_page_down
half_page_up page_down page_up top bottom prev_heading next_heading
prev_chapter next_chapter zoom_in zoom_out pan_left pan_right
scroll_left scroll_right expand open parent
```

- 键位示例：`q`、`ctrl+p`、`alt+left`、`shift+tab`、`f1`、`space`、`enter`
- keymap 只作用于普通阅读模式；搜索框和弹窗内部按键仍固定
- 帮助/命令面板按当前 keymap 显示实际按键；状态栏上下文提示也会跟随自定义键位
- `Ctrl-C` 始终退出，不受 keymap 影响
- 配置解析、未知字段、未知 action/键、非法颜色/宽度都会给出带文件路径的错误

## 设计

```text
src/
  main.rs       入口
  cli.rs        参数解析、TUI 生命周期、doctor
  app.rs        状态、滚动、后台渲染任务、重载
  doc.rs        文档模型（Block / Inline / ImageRef）
  markdown.rs   pulldown-cmark 事件 → 文档模型
  layout.rs     宽度相关的排版（换行、列表、引用、表格、图片占位）
  highlight.rs  syntect → ratatui spans
  images.rs     图片尺寸计算、解码、SlicedProtocol
  diagrams.rs   PlantUML / Mermaid 外部命令 + 磁盘缓存
  ui.rs         ratatui 绘制、状态栏、命令面板/帮助
  ansi.rs       --print 的 ANSI 输出
  links.rs      锚点/相对路径解析、外部链接打开
  recent.rs     最近文件列表
  remote.rs     http(s) 下载与 URL 相对链接解析
  搜索面板/跨文件结果在 app.rs + ui.rs
  state.rs      会话、每文件滚动/侧栏/展开目录、书签
  config.rs     TOML 配置、主题覆盖、UI 指标校验
  keymap.rs     命令枚举、默认键位、配置覆盖
  theme.rs      颜色主题
```

关键决策：

1. **先建文档模型，再做宽度相关布局**。Markdown 解析与终端宽度解耦；
   终端 resize 时只需重排，不需要重新解析。
2. **按行滚动，图片单独定位**。正文是 `Vec<Line>`；图片在布局时登记为
   `PlacedImage { y, height }`，绘制阶段用 `SlicedImage` 把负偏移/超出视口的行裁掉，
   因此图片可以像普通段落一样被逐行滚过。
3. **图表异步 + 缓存**。图片解码和图表渲染放在 2 个后台线程；结果通过 channel
   回到 UI 线程。图表缓存命中时只解码 PNG。
4. **搜索在渲染后的行上做**。查询和匹配位置作用于 `Vec<Line>`，所以高亮能跨样式
   span 精确切分；布局变化（resize、图片加载完成）后会自动重算匹配。
5. **标题层级靠排版而不是字号**。终端字体尺寸固定，H1 用整行 `━` + 粗体亮色，
   H2 用文字宽度 `─` + 粗体，H3 以下靠颜色和粗体区分；不显示 `#` 前缀。
6. **三栏布局**。左侧文件树、中间正文、右侧 TOC 都是可开关的 docked 面板；
   面板宽度随终端宽度收缩，关闭面板会重新计算正文宽度并重排图片。
7. **失败可见**。单张图片或图表失败只影响该块，正文仍可读，错误会显示在对应位置。

## 安全提示

图表渲染会把 Markdown 里的图表源码交给外部工具（PlantUML / Mermaid CLI）。
这些工具本身能力很强（例如 PlantUML 的 `!include` 可以读取本地文件），因此：

- 只对可信文档开启图表渲染；
- 阅读不可信 Markdown 时使用 `md-rs --no-images <file>`；
- SVG 也可能引用本地/内嵌资源，不要在不可信文档上盲目开启图片；
- `MD_RS_PLANTUML` / `MD_RS_MERMAID_CMD` 属于可信配置，不要从文档内容里读取；
- 直接打开 URL 会让 `curl` 请求该地址，注意内网/SSRF 和隐私边界。

远程图片目前不会自动下载，这也是出于隐私/SSRF 考虑。

## 已知限制

- 远程 http(s) 图片尚未支持（`data:` 也不支持）
- GIF 取首帧，不播放动画；SVG 只渲染静态内容
- SVG 中的外部资源（图片、字体）依赖系统环境和 `resvg` 的解析规则
- 图文混排中，行内图片会被提升为独立的图片块
- 搜索基于“排版后的行”，跨行折断的词不会被匹配；正则以单行为单位
- 跨文件搜索优先用 `rg`（遵循 `.gitignore`）；回退扫描只覆盖当前文件树中的 Markdown/文本文件
- 跨文件结果跳转按源行文本定位渲染行；极端重复/超长换行内容可能落在相邻渲染行
- 文件树只显示包含 Markdown/文本文件的目录，以及 `.md/.markdown/.mdown/.mkd/.txt` 文件；
  默认跳过隐藏文件/目录、`.gitignore` 命中的文件，以及 `target`、`node_modules`、`dist` 等常见构建目录；
  文件树按需展开，启动只读根目录一层；过滤、快速打开和跨文件搜索才按需扫描，并限制 2 万条目 / 500 ms
- 文件树过滤匹配相对路径子串（大小写不敏感）；`H`/`R` 只影响当前会话
- 终端过窄时侧栏会压缩到最小宽度；仍不够用可按 `e` / `o` 关闭侧栏
- Mermaid 没有内置 ASCII/文本图渲染；文本图模式只影响 PlantUML
- 鼠标选择只覆盖正文区域，不覆盖侧栏；侧栏支持单击和滚轮。终端原生选择仍可用 Shift+拖拽（取决于终端）
- 自动复制优先用本地剪贴板工具，同时发送 OSC 52；远程/受限终端是否支持取决于终端/tmux 配置
- tmux 下如果鼠标事件被 tmux 截获，需要 `set -g mouse on`，或用 Shift+拖拽走终端原生选择
- 链接支持文内锚点、相对 Markdown/本地文件和 http(s)/mailto；未知 scheme 不会自动打开；
  `--print` 在彩色输出时默认写 OSC 8 超链接，可用 `--no-hyperlinks` 关闭
- 代码块默认换行；切到截断模式后可用 `←/→` 横向滚动，`y` 仍会复制完整源码而不是可见行
- 远程 Markdown 直读依赖外部 `curl`（默认 10 MiB / 30 秒上限，只允许 http/https 和同协议重定向）；
  远程文档里的相对图片不会下载，相对链接会按源 URL 解析后交给浏览器
- 无参数启动优先恢复上次会话；想强制打开目录选择器请用 `md-rs .`
- `state.json` 当前版本为 2；读取到 v1 会自动补齐新字段，未知/损坏状态回退默认值
- 远程 URL 的会话记录同时保存缓存路径和原始 URL；缓存文件被清理后该条记录自动失效
- TOC 折叠/过滤/深度只影响当前会话，不写入 state；过滤是标题子串匹配
- TUI 从 stdin 读取需要 Unix `/dev/tty`；`--print -` 无此限制
- 快速打开只扫描当前文件树根目录，隐藏目录、`target`、`node_modules`、`dist` 等会被跳过
- 表格过窄时会退化为“字段: 值”的堆叠布局
- PlantUML / Mermaid 依赖外部工具；纯 Rust 离线渲染 Mermaid 仍未成熟

## 路线图

- [ ] 远程图片 + 本地磁盘缓存（含大小/域名限制）
- [ ] GIF 动画播放
- [ ] SVG 交互/动画（静态 SVG 已支持）
- [x] 链接跳转/打开浏览器（文内锚点、相对文件、链接列表、前进/后退历史）
- [x] TOC 折叠层级、只显示某几级标题、过滤、当前标题吸顶
- [ ] 图片/图表“放大查看”浮层（zoom & pan）
- [ ] 可配置主题与图表主题（暗色 PlantUML/Mermaid）
- [ ] 监视文件变化自动刷新
- [ ] 更多 Mermaid 渲染后端（本地 Kroki / 自托管服务）

## 测试

```bash
cargo test
cargo clippy --all-targets
cargo fmt --check
```

`examples/sample.md` 覆盖了常用 Markdown、任务列表、表格、图片、PlantUML 和 Mermaid；
`examples/plantuml-components.md` 集中覆盖 16 种 PlantUML 图种（sequence/class/component/
deployment/activity/state/object/mindmap/WBS/JSON/YAML/salt/gantt/timing/network 等）。
`examples/novel-chapters.txt` 演示 TXT 小说的章节识别（目录页不会被当成章节）。
`examples/assets/sample.png` 是生成出来的测试图案，`examples/assets/sample.svg` 用来验证
SVG 栅格化（渐变、图形、文字）。

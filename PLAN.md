# md-rs 开发计划

原则：一次只做一个任务，完成后更新本文件、跑 `cargo fmt --check` 和 `cargo test`，再进入下一项。
不运行 clippy（用户要求，避免机器卡死）。

## 已完成基线

- [x] 链接跳转、锚点、相对文件、外部链接、链接列表、前进/后退历史
- [x] 代码块换行/截断/横向滚动、复制完整代码块
- [x] 快速打开、最近文件、目录启动、TUI stdin、http(s) URL
- [x] 每文件滚动/侧栏/展开目录、会话恢复
- [x] 多标签页、可点击 tab bar、关闭按钮、稳定标签顺序
- [x] 文内书签、文件书签
- [x] 鼠标悬停 URL、复制 URL、`--print` OSC 8

## 任务列表

### 1. 搜索核心 [x]
- [x] 搜索框光标左右移动、Home/End、Delete
- [x] 大小写敏感开关
- [x] 全词匹配开关
- [x] 正则搜索开关与错误提示
- [x] 搜索模式状态栏显示
- 验收：`/\bfoo\b`、`(?i)foo` 等模式可用；光标可编辑；非法正则显示错误且不崩溃
- 测试：搜索匹配单元测试、光标编辑单元测试

### 2. 搜索结果面板 + 跨文件搜索 [x]
- [x] 当前文件结果列表面板（上下文/行号/跳转）
- [x] 跨文件搜索（优先接 ripgrep，回退内置扫描）
- [x] 结果列表按文件分组、键盘/鼠标选择
- 验收：可以从结果面板跳到文件的具体行

### 3. 配置、键位、主题 [x]
- [x] TOML 配置文件与默认值
- [x] 自定义 keymap
- [x] 主题/代码主题/宽度/侧栏默认值
- [x] 运行中按 `T` 切换明暗主题（命令面板可直达 dark/light），保留 `[theme]` 覆盖与 `NO_COLOR`
- [x] 配置校验与错误提示
- 验收：不改代码即可调整常用键位和主题

### 4. TOC 增强 [x]
- [x] 折叠/展开层级
- [x] 只显示到 H2/H3
- [x] TOC 过滤
- [x] 当前标题吸顶
- 验收：长文档中 TOC 可折叠、过滤并保持当前标题可见

### 5. 文件树增强 [x]
- [x] 文件名过滤
- [x] 隐藏文件开关
- [x] 手动刷新
- [x] `.gitignore` 支持
- [x] 符号链接处理
- 验收：大仓库中可过滤、刷新并正确显示/跳过文件

### 6. 选择与复制 [x]
- [x] 键盘选择（Shift+方向键等）
- [x] 双击选词、三击选行
- [x] Shift+点击扩展选择
- [x] 复制当前章节/整篇文档/链接
- 验收：不依赖鼠标也能选择并复制正文

### 7. 文件监听 + 编辑器 [ ]
- [ ] 文件变化自动 reload
- [ ] `$EDITOR +line` 打开当前文件
- [ ] 退出编辑器后自动刷新
- [ ] `--watch` 模式
- 验收：外部修改或编辑保存后无需手动 `r`

### 8. 命令面板与帮助 [x]
- [x] 命令模式/命令面板
- [x] 可搜索帮助
- [x] 动态快捷键提示
- 验收：常用操作无需记全部键位

### 9. 标签/书签/会话细节 [x]
- [x] 标签拖动重排、溢出指示、关闭其它/全部
- [x] 命名书签、书签搜索
- [x] 每标签搜索/选择状态
- [x] 远程 URL 进入最近/会话
- [x] state 版本迁移

### 10. 内容渲染 [x]
- [x] 数学公式
- [x] 宽表格横向滚动
- [x] 代码语言标签/可选行号
- [x] 图片 zoom/pan、远程图片、GIF 动画
- [x] Mermaid ASCII 后端
- [x] PlantUML 文本图失败时自动回退图片，错误信息带上真实报错与 `@start...` 图类型
- [x] Graphviz 缺失或 `GRAPHVIZ_DOT` 失效时自动忽略坏值并用内置布局（smetana）重试文本图

### 11. 终端体验 [x]
- [x] 底部常驻快捷键提示
- [x] 终端标题
- [x] Ctrl-Z 挂起/恢复
- [x] TUI `NO_COLOR`、自动明暗主题
- [x] bracketed paste
- [x] 帮助浮层滚动
- [x] 隐藏 TOC 后用更宽的正文列（默认 160）并保留左右边距
- [x] 正文左右分隔线可鼠标拖拽调整宽度（分隔线 1:1 跟随指针），双击复位
- [x] 文件树右边界与 TOC 左边界可鼠标拖拽调整宽度，双击复位
- [x] 文件树改为按需展开，启动只读根目录一层；递归扫描仅用于过滤/快速打开并带 2 万条 / 500ms 预算
- [x] TXT 小说章节识别：独立章节行转为标题并生成 TOC，目录页与标题/正文同行做特殊处理

### 12. 性能与分发 [x]
- [x] 大文档懒布局/虚拟滚动与基准
- [x] 图表/远程缓存清理和上限
- [x] shell completions / man page
- [x] `--doctor` 依赖自检：PlantUML PNG/文本、Java/locale/Graphviz、curl/git/rg/字体/Mermaid 试渲染
- [ ] macOS/Windows 构建与打包（当前 Linux 环境未验证）
- [x] `--print` HTML 导出、TOC/行号/范围参数
- [x] 发布产物改为 Cargo `[[bin]]` target + `.cargo/config.toml` alias（替代 `build-musl.sh`）
- [x] `md-rs-dist` 打包 target：复制产物、生成哈希、同步 `dist/README.md`
- [x] `assets/plantuml.jar` 入库并作为默认 feature 在编译期内嵌（`--no-default-features` 提供小体积版）

### 13. mdBook 支持 [x]
- [x] 自动识别 `book.toml` / `SUMMARY.md`，支持自定义 `[book] src`
- [x] 目录启动时按 SUMMARY 顺序打开第一章
- [x] 文件树根定位到 book 的 `src` 目录
- [x] `Ctrl-P` 按章节标题显示并优先列出 SUMMARY 章节
- [x] `{` / `}` 上一章 / 下一章
- [x] `{{#include}}` / `{{#rustdoc_include}}` / `{{#playground}}`（行号范围、ANCHOR）
- [x] 只允许包含 book 目录内文件
- 验收：在 mdBook 目录内启动可直接按章节阅读，include 展开正确
- 测试：`src/mdbook.rs` 单元测试（识别、顺序、include、越界拒绝）

### 14. 结构化文件查看（bat 风格） [x]
- [x] 文件树与快速打开纳入 json/jsonc/yaml/yml/toml/ini/cfg/conf/xml/csv/log
- [x] 以代码围栏方式复用 syntect 语法高亮，超长反引号自动加长围栏
- [x] 源码视图显示 `文件名 · 语言` 头部与行号（`--print` / `--html` 一致）
- [x] `--style full|header|numbers|plain` 与 `[ui] source_style` 控制样式
- [x] git 仓库中标记相对 HEAD 改动的行（gutter `│`）
- 验收：直接打开 JSON/YAML/TOML 文件可以看到高亮、头部和行号
- 测试：`src/markdown.rs`、`src/tree.rs`、`src/git.rs` 单元测试

## 非目标

编辑模式、LSP、插件系统、分屏、AI 总结。

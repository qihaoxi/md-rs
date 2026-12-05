# PlantUML 组件渲染 Demo

这份文档集中覆盖常见的 PlantUML 图种，用来检查 md-rs 的图片渲染、文本图渲染、缓存和
滚动布局。建议配合 TUI 看：

```bash
cargo run -- examples/plantuml-components.md
```

- 普通 `plantuml` 代码块默认渲染为终端文本图；TUI 里按 `a`（或启动时
  `--image-diagrams`）可全局切到图片，文本图失败时会自动回落到图片
- 标注了 `ascii` 的 `plantuml` 代码块即使切到图片模式也保持文本图
- 部分图种（JSON / YAML / 网络图）需要较新的 PlantUML，见文末说明

> 终端没有图形协议时会退化为 halfblocks；图片细节不如 kitty/iTerm2/sixel。
> 文本图的宽高受正文宽度限制，必要时关闭左右侧栏（`e` / `t`）。

## 1. Sequence（文本图）

```plantuml ascii
@startuml
autonumber
actor User
participant "md-rs" as App
database Cache
User -> App: open notes.md
App -> Cache: sha256(diagram)
Cache --> App: hit / miss
alt missed
  App -> App: plantuml -tutxt
end
App --> User: rendered page
@enduml
```

## 2. Class（文本图）

```plantuml ascii
@startuml
class Reader {
  +open(path)
  +scroll(lines)
}
class Layout
class Renderer
Reader --> Layout
Layout --> Renderer
@enduml
```

## 3. Component（图片）

```plantuml
@startuml
package "md-rs" {
  [CLI] --> [Parser]
  [Parser] --> [Layout]
  [Layout] --> [Renderer]
}
[Renderer] --> [Terminal]
[Renderer] --> [Diagram Cache]
@enduml
```

## 4. Deployment（图片）

```plantuml
@startuml
node "workstation" {
  [md-rs]
  [plantuml]
  [mmdc]
}
cloud "optional" {
  [Kroki]
}
[md-rs] --> [plantuml]
[md-rs] --> [mmdc]
[md-rs] ..> [Kroki]
@enduml
```

## 5. Use case（文本图）

```plantuml ascii
@startuml
left to right direction
actor Reader
usecase "Open document" as UC1
usecase "Search" as UC2
usecase "Toggle TOC" as UC3
Reader --> UC1
Reader --> UC2
Reader --> UC3
@enduml
```

## 6. Activity（图片）

```plantuml
@startuml
start
:read markdown;
if (diagram fence?) then (yes)
  :render diagram;
else (no)
  :render text;
endif
:draw page;
stop
@enduml
```

## 7. State（文本图）

```plantuml ascii
@startuml
[*] --> Idle
Idle --> Parsing: open file
Parsing --> Rendering
Rendering --> Idle: done
@enduml
```

## 8. Object（文本图）

```plantuml ascii
@startuml
object "Document" as doc {
  title = "demo"
  blocks = 12
}
object "Block" as b {
  kind = "plantuml"
}
doc --> b
@enduml
```

## 9. Mindmap（图片）

```plantuml
@startmindmap
* md-rs
** Markdown
*** pulldown-cmark
*** Layout
** Images
*** PNG
*** SVG
** Diagrams
*** PlantUML
*** Mermaid
@endmindmap
```

## 10. WBS（图片）

```plantuml
@startwbs
* md-rs
** Parse
*** Markdown
** Render
*** Text
*** Images
*** Diagrams
@endwbs
```

## 11. JSON（图片）

```plantuml
@startjson
{
  "reader": "md-rs",
  "features": ["markdown", "images", "plantuml"],
  "diagrams": {"plantuml": true, "mermaid": false}
}
@endjson
```

## 12. YAML（图片）

```plantuml
@startyaml
reader: md-rs
features:
  - markdown
  - images
  - plantuml
@endyaml
```

## 13. Salt UI mockup（图片）

```plantuml
@startsalt
{+
  <b>md-rs</b>
  [Open] | [Search]
  [TOC]  | [Help]
}
@endsalt
```

## 14. Gantt（图片）

```plantuml
@startgantt
Project starts 2026-11-25
[Parse] lasts 2 days
[Layout] lasts 3 days
[Layout] starts at [Parse]'s end
[Render] lasts 2 days
[Render] starts at [Layout]'s end
@endgantt
```

## 15. Timing（图片）

```plantuml
@startuml
robust "md-rs" as R
concise "Layout" as L
@0
R is Idle
L is Idle
@1
R is Parsing
@2
L is Rendering
@3
R is Idle
@enduml
```

## 16. Network / nwdiag（图片）

```plantuml
@startnwdiag
network dmz {
  address = "210.x.x.x/24"
  web01 [address = "210.x.x.1"];
  web02 [address = "210.x.x.2"];
}
@endnwdiag
```

## 附：文本图与版本

PlantUML 的 `-tutxt` / `-ttxt` 文本图对 sequence、class、component、deployment、
state、object、usecase 等结构比较友好；activity、mindmap、WBS、JSON、YAML 等
图种的文本输出通常非常宽，必要时按 `a` 切到图片查看完整版。

JSON、YAML、nwdiag 需要较新的 PlantUML。Debian 自带的 1.2020.02 会报错。
md-rs 会自动尝试 `~/.cache/md-rs/tools/plantuml.jar`，也可以显式指定 jar：

```bash
MD_RS_PLANTUML_JAR=/path/to/plantuml-1.2026.x.jar \
  cargo run -- examples/plantuml-components.md
```

如果指定的可执行文件不是 jar，也可以使用 `MD_RS_PLANTUML` 指向包装脚本：

```bash
#!/bin/sh
exec java -jar /path/to/plantuml-1.2026.x.jar "$@"
```

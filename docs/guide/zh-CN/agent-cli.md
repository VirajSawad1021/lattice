# 让命令行工具用上 Lattice 的工具

编码 agent——`claude`、`codex`、`agy`、Cursor、Zed 等等——有自己的界面、技能和命令, 这也正是你用它的原因。它没有的, 是 Lattice 眼里的项目: 打开的文档和光标、编译诊断、编译出的 PDF 页码、由 Lattice 核实的参考文献。**设置 › AI 助手 › MCP** 页底部的 **让你的 agent 使用 Lattice** 一节通过 [MCP](https://modelcontextprotocol.io) 把这些借给它, 而这些 agent 本来就讲这个协议。

宿主默认**关闭**: 连接一个 agent(或自己打开)后才会打开。打开后, Lattice 在自己的支持目录里监听一个套接字: 权限 `0600`, 所在目录只有你能读, 而且只在 Lattice 运行且宿主开着时存在。关掉宿主, 套接字立刻关闭, 所有 agent 同时断开。
在 Windows 上, 宿主监听的是命名管道: 只有你自己的账户能打开它, 也拒绝其他电脑的连接。

## 连接 agent

打开 **设置 › AI 助手 › MCP**。这一节会列出在本机找到的 agent, 每个旁边一个 **连接** 按钮, 顶部有 **全部连接**。点「连接」就是你的同意: Lattice 把自己登记到该 agent(对所有文件夹生效), 并打开宿主。**移除** 把它撤掉, agent 配置里的其他内容不会变。

你在哪里都能进到这里:

- 标题栏的插头按钮(连接了 agent 之后才会出现)里有 **连接其他 agent…**;
- 命令面板(`⌘K`)里有 **连接 agent 到 Lattice…**;
- 在 Lattice 的终端里启动还没连接的 `claude`、`codex` 等 agent 时, 终端上方会出现一行提示: **连接** 直接连接, **以后再说** 关掉这一行(原生版另有 **不再提示**, 对这个 agent 不再出现)。每个 agent 在每次启动 Lattice 后只提示一次。连接之后请重启该 agent, 它才会重新读取 MCP 服务器。

在设置里搜索 `mcp`、`连接` 或 agent 的名字(`claude`、`codex`)也会打开同一个列表。

在 Lattice 的终端里, 一条命令就能连接找到的所有 agent:

```
lattice-mcp-bridge setup
```

`lattice-mcp-bridge setup claude codex` 只连接这两个, `lattice-mcp-bridge remove` 断开, `lattice-mcp-bridge status` 显示各自的状态。在 Lattice 终端之外运行时, 写命令的完整路径并加引号, 因为路径里有空格: `"$HOME/Library/Application Support/app.leo1oel.lattice/bin/lattice-mcp-bridge" setup`。该节 **其他 agent** 一行显示的就是这个路径。

各 agent 的连接方式:

| agent | Lattice 怎么连接 |
| --- | --- |
| Claude Code、Codex、Gemini CLI、Antigravity(`agy`)、GitHub Copilot CLI、Factory Droid、Amp、Qwen Code、Devin | 该 agent 自己的 `mcp add` 命令, 用户范围 |
| Claude Desktop、Cursor、Zed、Goose、Cline、Kiro、opencode | 改它的配置文件: Lattice 只增删名为 `lattice` 的一项, 注释和其他内容原样保留, 并先在文件旁留一份 `.lattice-backup` 备份 |

已经打开的应用(Claude Desktop、Cursor、Cline、Kiro、Devin)只在启动时读取服务器, 所以这一节会提示你重启它。

每个登记都指向同一个固定的程序: Lattice 支持目录里的桥接程序链接(`…/app.leo1oel.lattice/bin/lattice-mcp-bridge`), Lattice 每次启动都会把它重新指向自己 app 里的桥接程序。所以挪动或更新 Lattice 不会让登记失效。在 Windows 和 Linux 上, 这个固定的程序是一份拷贝, 而不是链接: Windows 上建符号链接需要开启开发者模式, Linux 的 AppImage 每次启动都挂在新的位置、退出就消失。Windows 放在 `%LOCALAPPDATA%\app.leo1oel.researchwriter\bin\lattice-mcp-bridge.exe`, Linux 放在 `~/.local/share/app.leo1oel.researchwriter/bin/lattice-mcp-bridge`。agent 打开期间会一直运行桥接程序, 而 Windows 不允许覆盖正在运行的程序, 所以更新时会先把旧文件改名挪开, 再放入新文件, 下次启动时删掉挪开的文件。
不同系统的 agent 列表不同: Claude Desktop 只有 macOS 和 Windows 版。Windows 上找命令时, 会读注册表里用户和系统的 `PATH`, 再加上 `%APPDATA%\npm`、`%USERPROFILE%\.local\bin`、scoop 的 `shims` 和 `.bun\bin`, 依次尝试 `.exe` 和 `.cmd`。「连接」只登记 Windows 本机的 agent; WSL 里的 agent 用 `/mnt/c/…` 路径运行同一个桥接程序, **其他 Agent** 一行会把这个路径和 Windows 路径一起列出。
桥接程序只负责转发消息: 它通过宿主写在该目录里的会话文件(权限 `0600`)找到正在运行的 Lattice, Lattice 退出再启动后, 它会自动连上新的会话。

Lattice 没开时, 桥接程序会立刻回答 agent 的启动并列出工具; 调用会返回「Lattice 没有运行」, 打开 Lattice 后再调用即可。由 Lattice 自己的助手面板启动的 agent 不会从桥接程序得到工具, 因为面板已经有了。

不在列表里的 agent, 在它注册 MCP 服务器的地方把桥接程序路径作为命令填入, 不带参数。只有终端、没有 MCP 的程序可以运行 `lattice-mcp-bridge tools` 列出工具, 用 `lattice-mcp-bridge call <工具> '{"path": "main.tex"}'` 运行一个; 答复会打印出来, 调用被拒绝时退出状态为 1。

验证: 在 Lattice 的终端里(`` ⌃` ``)启动 `claude`, 让它读一个文件, 或者输入 `/mcp` 看 `lattice` 是否已连接。工具会显示为 `mcp__lattice__read_file` 等。

## 多个项目

每个窗口、每个窗口里的每个项目标签页都能访问。`list_open` 列出窗口、它们的项目标签页、哪个窗口和标签页在最前面、每个项目的文件夹, 以及其中打开的各类文档。其他工具都可以带一个可选的 `project`(文件夹或项目名); 不带时, 调用会去你最近使用的窗口和那里最前面的项目。没有打开的项目会被拒绝, 答复里会列出已打开的项目。

后台标签页里的项目只有名字和文件夹: 它的文件、批注和引用可以读写, 但没有光标和选区可读, 因为它没有显示在屏幕上。`read_selection` 和 `read_document` 会如实说明, 而不是猜。

## 它能做什么

读取:

- `list_open`——窗口、项目标签页和打开的文档, 以及哪些在最前面。
- `read_file`——项目里的文本文件。
- `read_document`——最前面的文档, 它的路径、全文和光标位置。
- `read_selection`——你选中的内容: 编辑器或 PDF 里的文字、表格里选中的单元格及其值、参考文献表单里选中的条目, 以及所在行。
- `list_annotations`——项目的批注, 含内容、状态和回复, 可按状态或文件筛选。
- `compile_status`——上一次编译的结果, 以及每个问题的文件、行号、级别和说明。
- `pdf_position`——屏幕上编译出的 PDF 的页码和总页数。
- `search_literature`、`cite`、`upgrade_bibliography`——和 AI 助手面板里同样的文献检索与参考文献改动: 引用由 Lattice 解析和核实, `upgrade_bibliography` 把预印本换成正式发表记录。

写入:

- `write_file`——在项目里写文本文件, 新建或覆盖。
- `create_document`、`edit_document`——在项目里建表格(`.lattice-sheet`)或白板(`.excalidraw`): `create_document` 新建并打开, `edit_document` 用 AI 助手面板自己的白板和表格操作读取或修改。和 `reveal` 一样, 项目必须在屏幕上。
- `reveal`——在屏幕上打开项目的某个文件并跳到某一行, 让你看到命令行工具在说什么。后台标签页里的项目会被拒绝: 没有窗口显示它。

在批注里和你讨论:

- `comment`——在某段文字上留一条带编号的批注, 用原文或行号指明那段文字。你会看到该段文字上的标记, 和署着该程序连接时所报名字的卡片, 你在卡片里回复。
- `reply`——在某条批注的讨论里回复。
- `ask`——在批注上向你提问, 这条批注随即显示为等你回答。你在卡片里用 **发送给** 加程序名回答: 回答交给那个程序, 批注随即显示为已回答, 程序通过 `wait_for_activity` 收到后卡片会注明。
- `propose`——为批注所指的那段文字提出一个替换。你接受之前什么都不会写入; 接受是一步撤销, 并在历史里增加一轮。你让程序改文件时, 它用自己的工具直接改; `propose` 只用于它想先听你意见的时候。
- `wait_for_activity`——一直等到你在该程序关注的批注上有了动作(它自己写的, 以及它回复过、提问过、提议过的): 你的回复、你对它问题的回答、你接受或拒绝它的提议。每次回答都带一个 `since` 标记, 程序把它带回来就只会得到更晚的内容, 重新连接也不会重复或漏掉; 没有新内容时, 超时后返回空(默认 60 秒, 最长 120 秒)。程序停止调用它时, 下次调用才会收到你的回答; 在那之前, 批注卡片会说明回答还没送到。

这些只改你的批注列表, 不改任何项目文件。批注只留在你的 Mac 上, 关联了 Overleaf 的项目也一样, 不会发到那边。在 Overleaf 面板的 **本地批注** 标签页里回复和回答它们。`ask` 和 `propose` 要求该项目正显示在屏幕上, 因为记录它们的修订轮属于那个窗口; `comment` 和 `reply` 对后台标签页里的项目也可用。对 `.bib` 文件提出替换会被拒绝; 你对程序提问的回答交给提问的程序, 而不是 Lattice 自己的 AI 助手。

改 Lattice 自己的界面:

- `interface_map`——窗口里所有可以隐藏的位置, 各带 id、名称、是否已隐藏或受保护, 各区域的浅色和深色颜色, 以及最近的改动和改动者。
- `interface_change`——隐藏或重新显示位置、给区域改色, 作为一次改动立刻应用到所有窗口。受保护的位置(设置、命令面板、**重置界面**)或不在地图里的 id 会让整次调用被拒绝。答复说明改了什么, 能截取窗口时还附一张窗口图, 程序可据此检查结果。
- `interface_undo`、`interface_reset`——撤回最近一次改动, 或显示全部位置并去掉所有颜色。

这四个工具也是 AI 助手面板自己的, 所以你也可以直接对面板说("把 Git 和历史按钮隐藏", "去掉工作区")。每次改动都列在**设置 › 外观 › 改动**里, 署名是助手面板或做出改动的程序, 并带**撤回**。这些工具只在 Mac 原生版里有。

其他都碰不到。项目外的路径会被拒绝, 想用 `..` 离开项目也一样。参考文献的 `.bib` 文件不可写: 条目只能通过 `cite` 和 `upgrade_bibliography` 加入, 这两个会解析并核实。图片、幻灯片和 Overleaf 都没有工具, 也打不开尚未打开的项目。写入不需要确认, 也不会离开项目或改动 `.bib` 文件。没有工具会写 `.research` 下的文件; 批注类工具只改批注列表, 它由 Lattice 自己保管在那里。

可以同时连接多个程序, 最多 16 个。标题栏里的插头按钮按各自报上的名字列出它们, 每个都有 **断开**; 断开的程序要重新启动才会再连上。日志里会记下每次调用是哪个程序发起的。

## 三个系统的差别

macOS 运行原生版, Windows 和 Linux 运行经典版。两者通过同一个程序 `lattice-mcp-bridge` 提供同一套协议和工具, 差别如下:

| | macOS(原生版) | Windows(经典版) | Linux(经典版) |
| --- | --- | --- | --- |
| 宿主监听 | 支持目录里的 Unix 套接字 | 只有你的账户能打开的命名管道 | 数据目录里的 Unix 套接字, 权限 `0600` |
| 桥程序的位置 | `~/Library/Application Support/app.leo1oel.lattice/bin/lattice-mcp-bridge`(指向应用的链接) | `%LOCALAPPDATA%\app.leo1oel.researchwriter\bin\lattice-mcp-bridge.exe`(副本) | `~/.local/share/app.leo1oel.researchwriter/bin/lattice-mcp-bridge`(副本) |
| 宿主开关 | 一项设置 | 数据目录里的文件 `mcp/host.json` | 数据目录里的文件 `mcp/host.json` |
| 工具 | 全部 19 个, 外加原生版的窗口和面板工具 | 14 个: 19 个去掉 `comment`、`reply`、`ask`、`propose`、`wait_for_activity` | 同样 14 个 |
| 终端里刚启动的 agent 的连接提示 | 有 | 没有 | 有 |

经典版把宿主开关存在文件里, 而不是设置存储里: `lattice-mcp-bridge setup` 要在 Lattice 之外把宿主打开, 而网页的存储它够不到。文件内容是 `{"enabled": true}` 或 `false`; 连接 agent 或你自己打开之前是**关闭**的, 正在运行的 Lattice 一秒内就会发现改动, 这个选择在重启和更新之后保留。点连接按钮和运行 `lattice-mcp-bridge setup` 都会写这个文件。

经典版的每个窗口都是网页, 所以每次调用 Lattice 都会向每个窗口询问它显示的内容: 文档和光标、选区、编译、PDF 页码和打开的文档。两秒内没有回答的窗口只按它的项目标签命名, 和后台标签一样, `read_document`、`read_selection` 会如实说明。没有指定 `project` 的调用交给最近用过的窗口。`write_file`、三个文献工具和 `list_annotations` 在 Lattice 的 Rust 核心里运行, 与原生版是同一份代码; `reveal`、`create_document`、`edit_document` 交给显示该项目的网页, 用 AI 助手面板自己的画板和表格操作。在浏览器标签页里显示的工作区(`--browser-host`)和其他窗口一样被询问, 由宿主转发给那个页面; 没有打开任何标签页的无头运行没有窗口可问, 因此不列出任何项目。

经典版终端的 `PATH` 同样以桥程序所在目录开头, 所以不带路径也能运行 `lattice-mcp-bridge setup`。终端里的连接提示只有 Linux 有: Windows 报告的是 shell 的子进程, 对多数 agent 来说是 `node` 或启动器, Lattice 宁可不提示也不提示错。

Lattice 没有运行时, `lattice-mcp-bridge tools` 和 agent 启动时仍能从 `offline.json` 列出工具: 它是 Lattice 每次启动时写进数据目录的工具目录副本。

## 日志

每次调用都会写进 Lattice 的日志(**设置 › 日志**, 或 **设置 › AI 助手 › MCP** 里 MCP 宿主一节的 **打开日志**), 一行一条, 记工具名、它碰到的路径, 以及是否被拒绝。日志不保存文件内容。

## 与 AI 助手的工具差在哪里

AI 助手面板的工具来自 Synara, 而 Synara 在自己的源码里声明这些工具, Lattice 以固定版本打包它。这个宿主在 Lattice 里声明工具, 所以两份清单是分别写的: 参考文献工具跑的是同一份代码(Lattice 两条路都会解析并核实每个引用), 但加到一边的工具不会自动出现在另一边。命令行工具拿到的是上面这些写作相关的工具; 面板保留它原有的幻灯片、图片和 Overleaf 工具; 白板和表格工具是面板自己的代码, 由 `create_document` 和 `edit_document` 调用。

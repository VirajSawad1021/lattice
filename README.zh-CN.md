<div align="center">

<a href="https://lattice-writer.github.io/lattice/">
  <img src="./src-tauri/icons/app-icon.svg" alt="Lattice" width="80" />
</a>

<h1>Lattice</h1>

macOS 上的本地优先原生 LaTeX 与 Typst 工作区：论文、文献、合作者和 AI 智能体在同一个窗口里

[下载](https://github.com/lattice-writer/lattice/releases/latest)&emsp;[在浏览器中试用](https://lattice-writer.github.io/lattice/demo/)&emsp;[使用指南](https://lattice-writer.github.io/lattice/guide/zh-CN/)&emsp;[官网](https://lattice-writer.github.io/lattice/)&emsp;[观看短片](https://lattice-writer.github.io/lattice/#film)&emsp;[更新日志](https://github.com/lattice-writer/lattice/releases)&emsp;[开发者文档](docs/README.md)&emsp;[反馈](https://github.com/lattice-writer/lattice/issues)&emsp;[English](README.md)&emsp;[Türkçe](README.tr.md)

[![Release](https://img.shields.io/github/v/release/lattice-writer/lattice?style=flat-square&label=release&color=556324)](https://github.com/lattice-writer/lattice/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/lattice-writer/lattice/ci.yml?branch=main&style=flat-square&label=checks)](https://github.com/lattice-writer/lattice/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0%20%2F%20GPL--3.0-556324?style=flat-square)](#许可)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.webp" />
    <img src="docs/images/hero-light.webp" alt="Lattice 打开一篇 LaTeX 论文：左侧是项目文件树和文献库，中间是 main.tex 源码，右侧是编译后的 PDF" width="900" />
  </picture>
</p>

## 为什么是 Lattice

一篇论文不只是一个 `.tex` 文件：还有要核对的 PDF、要引用的文献、合作者的批注、支撑结果的代码和图表，以及和你一起改稿的智能体。
Lattice 把它们放进同一个基于 GPUI 和 Zed 编辑器构建的原生 Mac 应用里。
项目始终是磁盘上的普通文件夹：离线可用，能用任何编辑器打开，也能直接放进 Git；Overleaf 只是同步对象，论文本身留在你的 Mac 上。

## 写作

源码与 PDF 并排显示（也可以把 PDF 放到独立窗口，方便双屏写作），输入时就有补全和诊断，支持 SyncTeX 双向跳转，用你自己的 TeX Live 一键编译。
对于 LuaLaTeX 项目，**LuaLaTeX 实时预览** 通过 `rtex` 在你打字后片刻内将正在编辑的段落绘制到 PDF 上，无需等待完整编译。
把 `.tex` 标签页从 **源码** 切换到 **可视化**，就能在同一个编辑器里阅读和编辑排版后的标题、强调、公式、列表和图片。
Lattice 也支持编写和编译 [Typst](docs/guide/zh-CN/typst.md)（`.typ`）文档，边写边编译预览，提供诊断信息和 Typst Universe 宏包支持；只需一次性下载约 22 MB 的 Typst 支持，无需安装 TeX。

大纲栏跟随章节，`\cite` 键悬停即显示文献，六种带含义的高亮笔标出还要处理的地方。
可以从 NeurIPS、ICML、ICLR、ACL、CVPR（含 rebuttal）、AAAI、IEEE、ACM、清华大学和中国科大学位论文或空白 Typst 模板新建项目；也可以在现有代码仓库里使用 **从模板新建稿件…**，让分析脚本、数据和多篇论文共用同一个工作区与 AI 助手上下文。
**导出 arXiv 提交包** 生成一个能独立编译的 ZIP。
打开内置的 **终端** 面板（`⌃\``）即可在项目文件夹中运行登录 Shell、搜索回滚历史，或按 `⌘R` 直接运行代码文件。
面板可任意停靠，在写作、阅读和文献布局之间切换，也能保存自己的工作区。
网页链接可以在默认浏览器中打开，也可以在与编辑器、PDF 并排停靠的 **浏览器** 面板中打开，该面板保留自己的登录状态（设置 › 编辑编译 › 链接打开位置）。

## 修改

<img src="docs/images/review.webp" alt="批注面板处于第 2 轮，有三条修改建议待审阅；智能体对摘要开头一句的改写在 main.tex 中内联展开，带接受、拒绝和重试按钮" width="900" />

选中文字即可 **校对** 或 **润色**，原地修改，每处修改都附理由。
在源码或 PDF 上批注，再按批注逐轮修改：智能体为每条批注提出一处修改，你在原处接受或拒绝。
批注和 Overleaf 评论也会在 PDF 旁排成一列，每条都标出在页面上的位置，可以直接阅读、回复和标记已解决。
**导出评阅 PDF** 把勾选的批注以标准 PDF 注释写进编译好的 PDF 副本，合作者用预览、Acrobat 或 Zotero 都能看到。

### 用你自己的智能体

Agent 面板运行 [Claude Code](https://github.com/anthropics/claude-code) 或 [Codex](https://github.com/openai/codex)，也可以是 Mac 上的其他智能体命令行工具，比如 Cursor、Antigravity（`agy`）、OpenCode 或 Droid，都用你自己的账号登录。
也可以在「设置 › AI 助手 › 模型端点」中接入你自己的 OpenAI 或 Anthropic 兼容 API：填写地址、密钥（保存在钥匙串中）和模型名称，通过 Pi 直接运行，无需安装命令行工具。
Lattice 不自带模型，也没有自己的 AI 订阅。
智能体能读项目和文献、修复编译错误、编辑文件；每处改动都以差异显示，可以审阅或撤销。
它也能用你给这个命令行工具添加的 MCP 服务器，比如 Zotero 或 Heptabase：见 [Zotero, Heptabase and the Agent panel](docs/zotero-and-notes.md)。
反过来，在「设置 › AI 助手 › MCP」里点一下，就能让本机（macOS、Windows 或 Linux）的任意外部智能体（如 Claude Code、Codex、Cursor）通过 MCP 用上 Lattice 自己的工具（Windows 和 Linux 提供其中 14 个）：见 [让命令行工具用上 Lattice 的工具](docs/guide/zh-CN/agent-cli.md)。

## 文献

<img src="docs/images/papers.webp" alt="左侧是文献库，中间以易读的页面打开 Attention Is All You Need，右侧是编译好的草稿 PDF" width="900" />

通过 arXiv ID、DOI、标题、链接、BibTeX 或本地 PDF 添加文献，也可以直接从 Zotero 文献库中勾选导入，在草稿旁以博客、论文或 PDF 的形式阅读。
一步引用，悬停即显示文献信息。
文献库可按引用情况排序、筛选和分组。
**检查引用** 会对照已发表记录（优先 Semantic Scholar，其余由其他来源补全）核查全部或选中的参考文献，按处理方式分组（待修复、待审阅、不完整、未检查、已保留、已验证），支持逐条应用或 **全部应用**，并在两次检查之间保留报告。

## 与 Overleaf 协作

<img src="docs/images/collab.webp" alt="main.tex 中带 Overleaf 评论高亮和合作者的实时光标，旁边是 Overleaf 面板的评论页" width="900" />

与 Overleaf 双向同步，支持实时在线状态、聊天、评论和修订。
合作者继续用 Overleaf，他们的编辑随打随到；别人都不需要安装 Lattice。
评论按对话呈现，每人一种颜色；页边审阅把评论和建议放在对应行旁边。

## 各种格式

<img src="docs/images/formats.webp" alt="notes.md 以排版好的 Markdown 文档打开，旁边是编译好的 PDF；项目文件树里还有同一项目的 .excalidraw 白板、HTML 页面、表格和幻灯片" width="900" />

块编辑的 Markdown 笔记、Excalidraw 白板（`.excalidraw`）、可交互的 HTML 页面和带公式的表格，都和论文放在同一个项目里。
幻灯片是基于 [Open Slide](https://github.com/open-slide/open-slide) 的 React 演示文稿：可以编辑、评论、让智能体修改，并直接在 Lattice 中放映。
**导入文件…** 可以带入 Mac 上的任何其他文件。

## 历史

<img src="docs/images/history.webp" alt="历史面板中智能体修改 main.tex 的条目展开为差异并带恢复文件按钮，旁边是编译好的 PDF" width="900" />

保存的版本、你和智能体的每次编辑以及 Overleaf 历史汇成一条时间线。
打开任意条目即可查看差异并恢复文件，也可以用 **对比…** 比较任意两个版本，并导出标出改动的 PDF（使用你 TeX Live 中的 `latexdiff`）。
**修订模式** 开启审阅跟踪：此后你输入的改动会在源码中标出，PDF 也可以一并标出，无需 Overleaf 会员即可逐条或全部接受、拒绝。
项目是 Git 仓库时，Git 面板会显示改动和拉取请求。

## 安装

Lattice 原生 Mac 版需要 macOS 14 或更高版本（Apple 芯片或 Intel 处理器均可），并使用你自己的 [MacTeX](https://tug.org/mactex/) 或 TeX Live 编译 LaTeX（Typst 不需要 TeX）。
还没有装 TeX？Lattice 可以替你安装 BasicTeX：这是「上手」清单的第一步，找不到 TeX 的编译也会提示安装。

1. 从 [最新版本](https://github.com/lattice-writer/lattice/releases/latest) 下载 `.dmg` 并把 Lattice 拖入「应用程序」：Apple 芯片下载 `Lattice-native_<version>_aarch64.dmg`，Intel 处理器下载 `Lattice-native_<version>_x64.dmg`（在「苹果菜单 → 关于本机」中，Apple 芯片显示 **芯片**，Intel 显示 **处理器**）。
   也可以用 Homebrew 安装：`brew install --cask lattice`。
   应用会自行更新，Homebrew 不负责升级它。
2. 打开一个文件夹、从模板新建，或连接 Overleaf 项目。
   项目菜单里的 **新手教程** 会打开一篇示例论文和「上手」清单，共六步，从编译 PDF 到让 AI 助手改写一段文字。

官方 Mac 版本经过签名和 Apple 公证，并会自动更新。

**Linux（实验性，经典版）。** Linux 版本运行的是经典 Tauri 应用。
通过 Linux 检查的发布版本会附带 x86_64 `.AppImage`（`Lattice_*.AppImage`），适用于 Ubuntu 22.04 及以上、Fedora 45 和类似发行版。
赋予可执行权限（`chmod +x Lattice_*.AppImage`）即可运行，使用系统发行版提供的 TeX Live 编译。
Linux 版会检查新版本并链接到 GitHub Releases，但不会自动更新，需要手动下载新版本。
内置 AI 助手需要系统安装 `bubblewrap` 和 FUSE（`fuse3`）、允许 bubblewrap 启动沙盒（非特权用户命名空间），以及 Linux 6.12 或更高内核；缺少任一项时助手会在无沙盒的情况下运行，面板会写明缺少什么、要安装或修改什么才能恢复沙盒（Ubuntu 24.04 上包括 AppArmor 设置 `kernel.apparmor_restrict_unprivileged_userns`），并在每轮结束时放回助手对 `.bib` 文件的改动，由你决定保留或丢弃。
在较旧的内核上，可在「设置 › AI 助手 › 环境」中开启降低隔离以继续运行。

**Windows（实验性，经典版）。** Windows 版本运行的是经典 Tauri 应用。
通过 Windows 检查的发布版本会附带未签名的 x64 安装程序 `windows-x64-experimental-setup.exe`，附 SHA-256 校验和与安装说明。
SmartScreen 可能会提示未知发布者。
Windows 版的内置 AI 助手在无沙盒模式下运行：安装 Claude Code 或 Codex，或在设置中配置模型端点即可使用；助手每轮结束后对 `.bib` 的直接改动会被放回原样，经你确认后才保留。Windows 版不支持自动更新；Lattice 可以在安装向导中替你安装 TeX Live，也可以自行安装。
要求与限制见 [Windows 指南](docs/windows.md)。

## 参与贡献

从源码构建请看 [CONTRIBUTING.md](CONTRIBUTING.md)、原生 Mac 版说明 [gpui/README.md](gpui/README.md) 以及 [开发者文档](docs/README.md)。
欢迎提交 bug 报告和拉取请求；大幅重构前请先开一个 [issue](https://github.com/lattice-writer/lattice/issues) 讨论。

## 致谢

Lattice 依托许多开源项目，主要包括：

- [Zed](https://github.com/zed-industries/zed)：其编辑器、搜索、Vim 模式和终端 crate 支撑了原生 Mac 版。
- [GPUI](https://www.gpui.rs/)（及 [gpui-fast](https://github.com/longbridge/gpui-fast) 与 GPUI Kit）：原生 Mac 版的 GPU 加速界面框架。
- [PDFium](https://pdfium.googlesource.com/pdfium/)：原生 Mac 版的 PDF 渲染引擎。
- [Typst](https://github.com/typst/typst)：`.typ` 文档的排版系统。
- [Univer](https://github.com/dream-num/univer)：电子表格引擎。
- [Open Knowledge](https://github.com/inkeep/open-knowledge)（`inkeep/open-knowledge`，Inkeep）：Lattice 早期可视化 Markdown 编辑器的起点；虽然现已替换为自研引擎，我们依然心怀感激。
- [Trellis](https://github.com/DanFessler/trellis)（Dan Fessler）：Lattice 工作区的可停靠面板布局。
  Uses Trellis by DanFessler - github.com/DanFessler/trellis.
- [Synara](https://github.com/Emanuele-web04/synara)（T3 Tools Inc. 与 Emanuele Di Pietro）：Lattice AI 助手背后的智能体运行时。
- [Open Slide](https://github.com/open-slide/open-slide)：驱动幻灯片演示文稿。
- [Excalidraw](https://github.com/excalidraw/excalidraw)：白板。
- [Tiptap](https://github.com/ueberdosis/tiptap) 与 [CodeMirror](https://codemirror.net/)：可视化 Markdown 编辑器，以及经典版的源码编辑器。
- [PDF.js](https://github.com/mozilla/pdf.js)：经典版的 PDF 查看器。
- [Tauri](https://github.com/tauri-apps/tauri)：Windows 和 Linux 经典版的桌面外壳。

## 许可

仓库中 `gpui/` 以外的部分（包括共享后端 `lattice-core` 和经典 Tauri 应用）采用 [Apache License 2.0](LICENSE)（另见 [NOTICE](NOTICE)），并包含由 T3 Tools Inc. 与 Emanuele Di Pietro 开发的 MIT 许可 [Synara](https://github.com/Emanuele-web04/synara) 智能体运行时。
0.1.341 及更早版本曾采用 GPL-3.0-or-later，并继续按该条款提供。
各组件许可见 [第三方声明](THIRD_PARTY_NOTICES.md)，运行时细节见 [Synara 集成说明](docs/synara-runtime.md)。

[`gpui/`](gpui/) 中的原生 Mac 应用因链接了 Zed 的 GPL-3.0-or-later crate，采用 **GPL-3.0-or-later**（[`gpui/LICENSE`](gpui/LICENSE)）；其中 `gpui/compat/` 和 `gpui/patches/` 保持 Apache-2.0，详见 [`gpui/README.md`](gpui/README.md#license)。
`gpui/` 以外的一切保持 Apache-2.0。

工作区的可停靠面板布局 Trellis（经典版中的 `@danfessler/trellis`、`@danfessler/trellis-react` 以及 [`gpui/crates/trellis/`](gpui/crates/trellis/README.md) 中的 Rust/GPUI 移植版）适用 **Trellis Public License v1.0（非商用）**，商业或营利性使用另有商业授权层级：详见 [`public/licenses/trellis-LICENSE.md`](public/licenses/trellis-LICENSE.md)、[`public/licenses/trellis-LICENSE-NONCOMMERCIAL.md`](public/licenses/trellis-LICENSE-NONCOMMERCIAL.md)、[`public/licenses/trellis-LICENSE-COMMERCIAL.md`](public/licenses/trellis-LICENSE-COMMERCIAL.md) 及 `gpui/crates/trellis/` 下的对应文件。
关于组合后的原生应用许可事实，见 [`gpui/README.md`](gpui/README.md#trellis-and-the-gpui-app)。
Uses Trellis by DanFessler - github.com/DanFessler/trellis.

> 法律与许可条款以英文 [README](README.md) 及仓库中的 `LICENSE` 文件为准。

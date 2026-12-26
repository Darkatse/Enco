---
name: enco-installation
description: "帮助用户安装、配置和使用 Enco，完成源码构建、home 初始化、模型与记忆配置、Telegram、Discord 与 QQ 渠道接入以及运行验证。面向用户侧部署与日常操作。"
---

# Enco 安装与使用

协助用户在选定的设备上构建、配置并运行 Enco。使用用户的语言说明操作及结果，沿用用户已经选定的目录、模型服务商、密钥名与渠道设置。

## 确认部署范围

先从用户说明或现有环境中确认以下信息，只补问影响当前步骤的缺失项：

| 事项 | 说明 |
|---|---|
| 主目录 | 默认 `~/.enco`，可通过环境变量 `ENCO_HOME` 改用其他路径 |
| 节点名 | 本机在 Space 中的名字，只能用小写字母、数字与单个连字符，之后不能改；默认取主机名第一个点之前的部分并转成小写，容器的主机名是随机的一串，Docker 里用 `--name` 写明 |
| 模型服务 | 回复与压缩使用的服务商（`deepseek`、`gemini` 或 `openai-compatible`）、模型名、窗口与输出上限，以及对应 API Key 的密钥名 |
| 记忆召回 | `[memory] embedding` 使用的向量模型 endpoint；是否启用可选的 `typesafe` 相关性过滤 |
| 接入方式 | 仅使用本地 CLI（`enco chat` / `enco send`），还是同时接入 Telegram、Discord 或 QQ（私聊或群聊） |

已有 `~/.enco` 时先执行 `enco status` 或检查现有文件。数据库模式版本 28 需要新库或由主人迁移旧库，Enco 不自动迁移已有数据；遇到旧库版本报错时，先向用户说明并确认备份或重建方案，不要直接删除 `~/.enco/.data/`。`.data/keys/` 里是本节点的三把私钥：解开已存密钥的 `secrets.key`，以及节点之间连接用的 `identity.key` 与 `endpoint.key`；缺了哪一把 `enco serve` 都拒绝启动，备份与迁移时与库一起保留。

## 构建与初始化

在 Linux 与 macOS 上，优先用安装脚本获取预编译版本，装好后执行 `enco init`，再按第 2 步检查：

```bash
curl -fsSL https://install.enco.sh | sh
```

脚本安装最新的正式版，还没有正式版时安装 nightly。要让 Enco 自己编写和修改插件，用户还需要安装 rustup；Enco 第一次构建插件时会说明需要哪个版本的工具链。用 Docker 部署时，参照 README 的 Docker 一节。

从源码构建时，仓库根目录的 `rust-toolchain.toml` 固定了所需的编译器版本（Rust 1.99.0）与 `wasm32-wasip2` 目标，`rustup` 会在首次调用时自动安装。

1. 从源码构建：在仓库根目录预取依赖并构建内置出厂插件，然后初始化主目录：

```bash
cargo fetch
for manifest in sdk/Cargo.toml evals/runner/Cargo.toml plugins/*/Cargo.toml; do
    cargo fetch --manifest-path "$manifest"
done
cargo xtask build-factory
cargo run -p enco -- init --name <节点名>
```

2. `enco init` 第一次运行时创立主目录的 Space，本机是它的第一个节点；不写 `--name` 时节点名取自主机名，主机名不合规则时它会要求写明。已经初始化的主目录再给另一个名字会失败，节点不能改名，`enco status` 的控制平面一节显示它的名字。`enco serve` 拒绝没有初始化过的主目录。`enco init` 不会覆盖已有的 `config.toml`，并会将宿主自带的 SDK 写入 `$ENCO_HOME/sdk/`。如果系统未能自动识别 IANA 时区，在 `$ENCO_HOME/config.toml` 的 `[owner]` 中补上 `timezone`（例如 `"Asia/Shanghai"`）。

## 配置模型、记忆与常驻指令

参照仓库中的 [examples/deepseek-gemini.toml](../../examples/deepseek-gemini.toml) 编辑 `$ENCO_HOME/config.toml`：

- 配置文件中永远只填写密钥名（如 endpoint 的 `secret = "DEEPSEEK_KEY"`），不要把密钥明文写进 `config.toml`。名字由字母、数字与下划线组成，原来的环境变量名可以照用。值不放进环境变量、systemd 单元、launchd 或 Docker 的配置，Enco 不从那里读；服务启动后由用户自己运行 `enco secret set <名字>`，值从标准输入读，终端里输入不回显（Docker 中用 `docker compose exec enco enco secret set <名字>`，用管道传入时加 `-T`）。
- Enco 作为服务运行时，Agent 的 shell 与插件的构建继承的是 launchd 或 systemd 给的环境，常常找不到 `cargo` 这样的程序。需要时在 `[env]` 里写出完整的 `PATH`（值原样设置，不展开 `$PATH`）并登记，不要改服务单元的环境。`PATH` 这类只关乎这台机器的变量写在 `$ENCO_HOME/node/config.toml` 里，每个节点都要的才写在 `config.toml` 里；写法见使用指南「子进程的环境」与「本节点的目录」。
- 需要向模型发送图片时，在对应的补全 endpoint 下添加 `accepts = ["image"]`。
- `[profile.default]` 指定 `reply` 与 `compaction` 所用的 endpoint 列表；需要自定义上下文组装时可加 `composer = { plugin = "<名字>", options = {} }`，不写则默认使用出厂 `composer`。
- 主人的常驻说明写在 `$ENCO_HOME/AGENTS.md` 中，与配置一样登记后才生效；关于这台机器要知道的事写在 `$ENCO_HOME/node/README.md` 中，同样登记后生效。
- 需要配置网页搜索与读取插件时，参照 [plugins/README.md](../../plugins/README.md) 添加 `[plugin.web.config]` 与 `[plugin.web.secrets]`。

## 接入 Telegram、Discord 与 QQ

需要接入聊天渠道时，按 [使用与渠道指南](../../docs/Usage.md) 填写配置并准备平台权限。每个渠道账号都必须写 `nodes = ["<节点名>"]`，由列表中的第一个节点运行它；endpoint 可以用 `nodes` 限定在部分节点生效，不写就是所有节点。`nodes` 里的名字必须是 Space 的节点，否则登记被拒绝。

- Telegram：配置 `[channel.telegram]`，将用户的数字 ID 作为字符串填入 `owner`，在 `secrets = { token = "TELEGRAM_BOT_TOKEN" }` 中写明密钥名。
- Discord：配置 `[channel.discord]`，将用户的 Discord ID 字符串填入 `owner`，绑定 `secrets = { token = "DISCORD_BOT_TOKEN" }`。提醒用户在 [Discord 开发者后台](https://discord.com/developers/applications)的 Bot 页面开启 **Message Content Intent**，使用 `bot` 与 `applications.commands` 作用域邀请 bot（私聊需与用户同在一个服务器），并仅在需要服务的频道授予查看频道、发送消息、在线程中发送消息、读取消息历史、附加文件与嵌入链接权限。
- QQ：主人自行部署 SnowLuma 并扫码登录小号；在 HTTP 服务打开 `enableWebSocket`、设置 `accessToken`、将 `messageFormat` 设为 `array`。配置 `[channel.qq]`，`plugin = "onebot"`，`base_url` 指向该 HTTP 服务，`owner` 为主人的 QQ 号，`secrets = { access_token = "ONEBOT_ACCESS_TOKEN" }`。同机部署时只监听本机。说明非官方接入的账号风控风险，发送带间隔，断线期间消息需重发；文字命令与手机私聊的正在输入见使用指南。
- 群聊与服务器频道隔离：仅当连接配置了 `group_profile` 时才服务群聊。该 profile 必须设置 `owner_context = false`、`requires_lifeline = false`，并显式列出不含记忆、文件与 shell 工具的安全白名单（如 `tools = ["web_search", "web_fetch"]`）。

## 启动、变更登记与验证

1. 启动后台服务并检查状态：

```bash
cargo run -p enco -- serve
```

在另一个终端验证运行状态：

```bash
cargo run -p enco -- status
```

2. 引导用户用 `enco secret set <名字>` 设好配置里指名的每个密钥；`enco status` 写明还缺哪些，设好后不用重启也不用登记。缺密钥的插件在本节点不可用，渠道账号等密钥设好再连接。
3. 服务首次启动会自动登记初始配置、常驻说明（`AGENTS.md` 与 `profiles/` 中的说明文件）、`node/` 下的文件与出厂插件。后续只要修改了 `$ENCO_HOME/config.toml`、常驻说明、`node/` 下的文件或 `$ENCO_HOME/plugins/` 下的源码，必须运行 `enco apply --reason "说明修改"` 才能生效；重启不会读取未登记的修改。登记配置时会对新增的使用发起一次最小真实调用，若因新用到的 endpoint 缺密钥、网络不通或模型参数不匹配而拒绝登记，按报错修复后重新 `apply`。
4. 核对 `enco status` 的输出，确认配置与各插件的运行中、已登记与 home 三层一致，且已启用的渠道连接处于正常状态。
5. 简要向用户汇总 `$ENCO_HOME` 位置、已生效的 endpoint 与渠道、服务启动方式，以及常用入口（`enco chat`、`enco send --image`、`enco apply`、`enco rollback`、`enco secret set`）。

# 使用与渠道指南

本文档说明 Enco 的日常命令、多模态输入输出、对话回溯、Telegram、Discord 与 QQ 渠道接入，以及配置和插件的登记与回退。配置字段的完整示例见 [examples/deepseek-gemini.toml](../examples/deepseek-gemini.toml)，插件目录结构见 [plugins/README.md](../plugins/README.md)。

## 目录与常用命令

默认主目录为 `~/.enco`（可通过环境变量 `ENCO_HOME` 修改）：

- `config.toml`：模型 endpoint、profile、记忆与渠道配置
- `AGENTS.md`：关于主人的常驻说明，登记后生效，只给启用主人上下文的 Session
- `profiles/<名字>.md`：对应 profile 的角色说明，登记后生效
- `node/`：只属于这一个节点的意图，登记后生效，别的节点不持有：`node/config.toml` 是本节点自己的配置，`node/README.md` 写关于这台机器要知道的事（见「本节点的目录」）
- `plugins/<名字>/`：本地源码插件目录
- `sdk/`：随宿主分发的插件 SDK
- `manual/`：由宿主根据当前运行代际自动生成的只读手册
- `workspace/`：新 Session 的默认工作目录
- `.data/`：Enco 的持久库（SQLite、内容寻址 blob、制品与已登记意图）。`blobs/` 存放 Agent 按路径读取的附件、图片与过长工具结果；对话与 `enco log` 里它们的路径以 `$ENCO_HOME` 开头，指的是主目录，你的终端里没有这个变量时要自己换上。那里还有已登记的插件源码清单与文件、`config.toml` 与 `node/config.toml` 的原文和本节点构建时生成的导航手册；模型服务与渠道的原始响应作为映射证据压缩存在库里。节点的启动与运行不依赖 `blobs/`，但删掉它之后，旧附件会无法读取，只有本节点持有的已登记源码与配置原文在对比、倒带或跟随 home 时也会取不到。数据库模式版本是 28；别的版本的库 Enco 拒绝打开，库保持原样，升级需要新库或由主人手工迁移。库旁边的 `enco.db.lock` 让同一个库同时只被一个 Enco 进程打开，Enco 运行时不要删除它。`keys/` 放本节点的私钥，只有本用户可读：`secrets.key` 用来解开密钥，库里的密钥值用它上锁；`identity.key` 与 `endpoint.key` 用于本节点与 Space 里别的节点之间的连接。三者的公钥都记在本节点的成员记录里，缺了哪个文件，或文件不是记录里的那一把，`enco serve` 拒绝启动。`relay.key` 是本节点所开中继的私钥，第一次声明中继时生成，记录里的是它签出的证书；它读不出或与证书不配时只是中继不服务，节点照常启动（见「加入与连接」）。保留与备份 `.data/` 时它们与库一起。

`config.toml` 中每个模型 endpoint 用 `plugin` 选定协议，`base_url` 是 HTTP(S) 服务地址，可以带路径，不能带凭证、query 或 fragment，渠道的 `base_url` 也是这样：`openai-compatible` 与 `deepseek` 走 Chat Completions，`openai-responses` 走 OpenAI Responses，`anthropic` 走 Anthropic Messages，`gemini` 走 Gemini Generate Content。`options` 里的字段按各家 API 的原名并进请求，例如 Anthropic 的 `thinking` 与 `output_config`、Responses 的 `reasoning`，但不能覆盖插件自己写的字段，也不能写插件保留的字段，例如 Chat 的 `stream_options` 与 Responses 的 `previous_response_id`。`openai-responses` 按每个会话不变的开头（模型、工具、开头的 system 消息与第一条 user 消息）算出 `prompt_cache_key`，同一会话的请求因此落在同一份提示缓存上，经过中转时也一样。补全请求默认流式：服务边生成边发，Enco 读完整份回复再解读，所以经过中转与 CDN 时，连接不会因为长时间没有数据被中间的代理断开；5 分钟收不到任何数据算超时，整个请求最多 30 分钟。`options` 写 `"stream": false` 改为非流式，用于不支持流式的兼容服务，回复整段到齐才返回，最多等 10 分钟；Chat Completions 的服务流式时不给用量会报 `missing usage`，也用这个选项解决。每种协议的配置示例见 [examples/](../examples/)。

### 节点的名字与 `nodes`

`enco init` 第一次在一个主目录里运行时，创立这个主目录的 Space，本机是它的第一个节点。节点的名字用 `--name` 给出，只能用小写字母、数字与单个连字符；不给时取主机名第一个点之前的部分并转成小写，例如 `Studio-Mac.local` 得到 `studio-mac`，主机名不合规则时要求写明 `--name`。节点不能改名：已经创立的主目录再给另一个名字会明确失败，不给名字则沿用原来的。`enco status` 的控制平面一节列出各节点的名字与各自声明的地址和中继，并标出本节点。没有运行过 `enco init` 的主目录，`enco serve` 拒绝启动并提示先初始化。`enco init` 要在 Enco 没有运行时执行：库被运行中的进程占着时它明确失败。

配置里占用节点资源的条目用 `nodes` 写明在哪些节点上生效，名字必须是 Space 的节点，写错的名字在登记时被拒绝：

- 渠道账号必须写 `nodes = ["<节点名>"]`。列表按偏好排序，由第一个节点运行这个连接；别的节点不打开它，状态里也没有它。
- endpoint 可以写 `nodes`，不写就是所有节点都用。在本节点不生效的 endpoint，profile 按顺序跳到下一个候选，登记时也不向它发探测请求。

### 加入与连接

一个节点要让别的节点够得着，才能发出票据。在已有的节点上：

1. 声明别的节点拨它的地址：`enco node set --address <ip:port>`，可以重复，同一族的地址共用一个端口；或者开一个中继：`enco node set --relay https://<host>:<port>`。两者都写进本节点的成员记录，经控制平面复制给每个节点；没给出的一项保持原样，`--no-addresses` 与 `--no-relay` 撤掉它。一次给出的几项要么都记下，要么都不记。
   - 中继开在本节点的 Enco 进程里，监听 URL 中的 TCP 端口，只接受混合后量子密钥交换，只放 Space 有记录的节点和持票据的节点通过；已被移除的节点也放，它要够得着一个成员才会被告知，成员随即挂断与它的连接。它的证书是自签的，由 `.data/keys/relay.key` 签出并写进成员记录，别的节点只信这一张；同一个 URL 再声明一次，证书不变。
   - 开关中继随即生效。新的 UDP 端口要在 Enco 重启之后才监听，这之前别的节点在那里拨不到它，`enco node set` 的结果与状态都写明要重启。
2. `enco node invite` 打印一张票据：只授权一个节点，十分钟内第一次使用有效。票据带着本节点声明的地址、Space 里所有的中继，以及一张让持票者通过这些中继的通行证。
3. 在新机器上运行 `enco join <票据> [--name <名字>]`。它建好库与钥匙，拨发出票据的节点，等自己的库里有了这条加入才返回；之后运行 `enco serve`。
4. 机器不是一直开着的，比如笔记本，就在它上面运行 `enco node set --often-offline` 写明；不写就算一直开着，`--always-on` 改回来。节点的列表会写明它经常离线，Agent 也看得到，决定把工作放在哪里时用得上。

加入时加上 `--witness`，这台机器就是见证者：它只参与 Space 怎样作决定，不运行对话，不接渠道，也拿不到任何密钥。

- 它的主目录里只有库与连接用的钥匙，没有配置与工作目录。是不是见证者在第一次运行 `enco join` 时定下，以后不变：加入没有做完时再运行一次，不写 `--witness` 也照旧。要换，就用空的主目录重新加入，已经是成员的先移除。
- 在它上面，`enco status`、`enco node list` 与 `enco node set` 照常，别的命令会写明该到哪些节点上去用。
- 配置的 `nodes` 里不能写它，对话也去不了它那里。
- 它的机器要和别的节点一样看管。它的库里有记忆、配置与常驻说明的原文；而且成员之间彼此信任，攻破了它，就改得了整个 Space 的记录。

一对节点里，知道怎么够着对方的一端就去拨：对方声明的地址，或 Space 里的中继。两端都知道就都拨，同时拨通时两条连接都留着。有直连时不走中继，中继不通也不影响直接拨得通的一对。两边都没有声明地址、Space 里也没有中继时连不上。改地址不会断开已有的连接；撤掉中继，只经它相连的一对会断。`enco node list` 逐行列出每个节点声明的地址与中继、本节点与那个中继和那个节点连没连上，以及没连上的原因，见证者与经常离线的节点另外写明；`--json` 中是 `control_plane`、`links`、`relays` 与 `unserved`。

本节点声明的中继没在服务时，状态把它列进需要关注的条目并写明原因：端口被别的程序占着，腾出来之后重启 Enco；私钥读不出或与记录里的证书不配，再运行一次 `enco node set --relay <同一个 URL>`，它用现有的私钥（没有就新建）签出新证书，别的节点随即改用它。

### 移除节点

机器丢了、不再用了，或要重装时，在别的节点上运行 `enco node remove <名字>`：

- 被移除的节点得知之后像收到 Ctrl-C 那样停机，此后 `enco serve` 拒绝启动，库原样留着。移除时它与任何一个成员连着，就当即得知；没有连着，要等它下次连上一个成员。
- 一直连不上任何成员的机器不会得知，会照旧运行它持有的对话与渠道，成员也不会去找它。机器在手边，就直接停掉它的 Enco；不在手边，就照下面换掉它知道的密钥。
- 移除不能撤销。同一台机器想回来，换一个空的主目录（`ENCO_HOME`）重新加入，它是一个新的节点。
- 名字随移除释放，可以给新加入的节点用；配置的 `nodes` 里写着这个名字的条目随即对它生效。没有节点用这个名字时，`enco status` 把这些条目列进需要关注的条目；这时再改 `config.toml`，要先去掉这个名字才登记得了。
- 移除收不回它读过的密钥。命令的结果与 `enco status` 列出它还能用的 Space 密钥：到各自的服务商那里换掉，再用 `enco secret set` 设上新的，设过的就不再列出。
- 它持有的根 Session 照常列出，写明在哪个节点上、那个节点已被移除。已经复制到别的节点的对话照常看得到，此后的只在那台机器的库里。给它们的输入照样接纳，但没有节点会处理，回执会这样说，`enco send --wait` 也不再等。要它们接着做下去，在要去的节点上用 `enco takeover` 接管（见「接管」），没有复制出来的那一段就没有了；移除之前用 `enco roam` 让它们去别的节点，什么都不会少。不要了的用 `enco archive` 归档，名字就空出来。
- 不能在本节点上移除自己，也不能移除领导控制平面的节点。

### 密钥

配置里只写密钥的名字：endpoint 写 `secret = "<名字>"`，插件与渠道账号写 `secrets = { <声明的凭证名> = "<名字>" }`。名字由字母、数字与下划线组成，原来的环境变量名可以照用。值由主人设给运行中的 Enco，Enco 不从环境变量读密钥：

```bash
enco secret set DEEPSEEK_KEY      # 从标准输入读值；在终端里输入时不回显，也可以用管道传入
enco secret list                  # 名字、范围、版本与能解开它的节点，不显示值
enco secret remove DEEPSEEK_KEY
```

- 这几条命令交给运行中的守护进程执行。新的主目录按 `enco init`、编辑 `config.toml`、`enco serve` 的顺序起来，再设 `enco status` 要求的密钥，不用重启。
- 缺密钥时，用到它的插件在本节点不可用，渠道账号不连接、等它设好，`enco status` 写明要设哪个密钥；设好之后不经登记就生效。只有登记时新用到的 endpoint 缺密钥会让登记被拒绝，因为登记要向它发一次真实的探测请求。
- 换一个值不用重启：工具与模型的下一次调用就用新值，渠道在它的 token 变化时重连。
- 密钥默认属于整个 Space；`--local` 让值只留在设置它的节点上，同一个名字在一个节点上只能是其中一种。

### 子进程的环境

Enco 启动的进程，即 Agent 在 shell 里运行的命令与插件的构建，继承守护进程自己的环境。这份环境来自 launchd、systemd 或启动它的终端，常常比登录 shell 少，例如找不到 `cargo` 或 `node`。要让这些进程多得到几个变量，写在 `config.toml` 的 `[env]` 里并登记：

```toml
[env]
PATH = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"
GH_TOKEN = { secret = "GITHUB_TOKEN" }
```

- 变量名由字母、数字与下划线组成，不以数字开头。值原样设置，不展开 `$PATH` 这样的引用：要给 `PATH` 加一个目录，就写出完整的 `PATH`。
- `{ secret = "<名字>" }` 把一个密钥的值交给进程（见「密钥」）。密钥在本节点打不开时，进程里没有这个变量，`enco status` 写明要设哪个密钥；设好之后下一条命令就拿得到，不用登记。经它交出的值在命令与构建的输出里显示为 `[redacted:<名字>]`。
- 每个进程另外总有 `ENCO_HOME`，值是本节点的主目录，由 Enco 自己设置，所以在 shell 里运行 `enco` 找到的就是这一个。`[env]` 里登记它会被拒绝。
- `config.toml` 里的变量每个节点都得到。只有这台机器需要的写在 `node/config.toml` 的 `[env]` 里，写法相同；两处给同一个变量赋值时，本节点的那一个生效。
- 登记之后，下一个 Round 的命令用上新的变量。一次应用里的构建，用的是这次应用成立之后本节点的进程会得到的变量：`node/config.toml` 先登记，带来新的 `config.toml` 时用其中的 `[env]`，所以"写上 `PATH`"与"登记一个构建时要用到它的插件"可以在同一次应用里完成，第一次启动也是这样；`config.toml` 没有变化时，构建用的是正在生效的那一份。构建找不到 `cargo` 或编译器时，报错写出它去找的名字，下一步指向这两张表。
- `enco status` 的环境一节列出生效的变量与各自登记在哪个文件。带主人上下文的 Session 也看得到它们：对话里有一段写明本节点的名字、系统与硬件、主目录与工作目录、这些变量与 `node/README.md`，开始时写一次，其中有什么变了就在末尾再写一次。没有主人上下文的 Session（例如群聊）只看得到主目录与工作目录，但它的工具白名单里若有 shell 或状态，仍然读得到变量。

### 本节点的目录

`node/` 里是只关乎这一台机器的意图，别的节点不持有它，Space 的登记也不引用它：

- `node/config.toml`：本节点自己的配置，现在只接受 `[env]`。别的表写在这里会让登记被拒绝，并写明它应当写在 `config.toml`。
- `node/README.md`：关于这台机器要知道的事，例如装了什么、目录怎样安排、有什么要当心。你与 Agent 都可以写；系统、核数与内存由 Enco 自己读出，不用写在这里。它只给启用主人上下文的 Session，Agent 就在这台机器上，或从别的节点来用这台机器时，都看得到登记的这一份；至多 64 KiB，超过回复模型窗口的十分之一时，Agent 看到的是它的位置，不是全文。

两者与别的意图一样，改了文件要经 `enco apply`（Agent 用 `self_apply`）登记才生效。不同的是这一条登记由本节点自己提交，不经控制平面：

- 它的编号写成 `<节点名>:<序号>`，例如 `mac:3`；Space 的登记照旧是一个数。`enco history` 把两种登记按本节点提交的先后列在一起。
- 一次应用先读完 home 里两边的文件与插件目录，读不出的一并报告，什么都不登记。都读得出时，同时改了两边就先登记 `node/` 的那一条，再登记其余的，结果里各写一段。后一条被拒绝或控制平面不接本节点的命令时，前一条已经生效并留着，这次应用报告失败并写明两件事；`node/` 的那一条自己不成立时，其余的不再登记。
- 控制平面不接本节点的命令时（见「控制平面」），`node/` 的修改照样能登记。
- `enco rewind mac:2` 把 `node/` 下的文件还原到那次登记，`enco rewind 7` 只还原其余的路径；路径与登记号不在同一边时明确失败。对比也只在同一边做，例如 `enco history --from mac:1 --to mac:3`；`--to home` 不写起点时同时看两边还没登记的修改，起点写 `registered` 是同一个意思。
- `enco rollback` 不退回 `node/` 的登记：这里没有要试用的代码，改文件再登记就是修复。
- 第一次启动时 `node/` 里已有文件的话，两边都通过检查才登记，`node/` 的那一条在先；任何一边不成立，启动失败，什么都不登记。
- `enco init` 建好空的 `node/`，要用的时候再添文件。

### CLI 命令

| 用途 | 命令 |
|---|---|
| 初始化主目录与 SDK，第一次时创立本节点的 Space | `enco init [--name <name>]` |
| 以票据加入一个 Space（见「加入与连接」） | `enco join <ticket> [--name <name>] [--witness]` |
| 发出让一个新节点加入的票据 | `enco node invite` |
| 列出 Space 的节点、它们的地址与中继和连接 | `enco node list [--json]` |
| 移除一个节点（见「移除节点」） | `enco node remove <name> [--json]` |
| 声明本节点的地址与中继，以及它是不是经常离线 | `enco node set [--address <ip:port> ... \| --no-addresses] [--relay <https://host:port> \| --no-relay] [--often-offline \| --always-on] [--json]` |
| 启动后台守护进程 | `enco serve` |
| 进入交互式终端对话 | `enco chat [--session <name>]` |
| 发送单条消息或文件 | `enco send [--session <name>] [--wait] [--file <path> ...] [text]` |
| 查看运行中、已登记与 home 三层状态 | `enco status [--json]` |
| 构建并登记改动过的配置、常驻说明与插件源码 | `enco apply [--reason "..."] [--json]` |
| 查看登记历史或对比差异 | `enco history [--from <point>] [--to <point>] [--before <registration>] [--json]`，`<point>` 是登记号、`registered` 或 `home` |
| 将 home 中的文件还原到某次登记 | `enco rewind [--overwrite] <registration> [config.toml \| AGENTS.md \| profiles/<name>.md \| plugins/<name> \| node/config.toml \| node/README.md ...]` |
| 机械回退最近一次登记中仍在生效的部分 | `enco rollback` |
| 创建工具插件骨架或导出出厂插件源码 | `enco plugin scaffold <name>` |
| 改名已登记的插件，`config.toml` 里的旧名一起换掉，保留身份与历史 | `enco plugin rename <name> <to> [--reason "..."]` |
| 查看会话列表、日志或检视某次模型请求 | `enco sessions [--archived]`、`enco log [--session <name-or-id>]`、`enco inspect [--session <name-or-id>] [--attempt <id>]` |
| 取消当前 Run 或叫停会话子树 | `enco cancel [--session <name>]`、`enco halt [--session <name>]` |
| 让一个根会话连同它的子会话到另一个节点上继续（见「漫游」） | `enco roam <session> <node>` |
| 持有它的节点连不上时，让本节点接着一个根会话连同它的子会话（见「接管」） | `enco takeover <session> [--confirm]` |
| 单向归档会话及其子树 | `enco archive <session>` |
| 将对话回溯到指定日志位置 | `enco backtrack [--session <name>] <epoch>:<seq>` |
| 设置会话工作目录 | `enco working-dir <session> <path>` |
| 切换会话 profile 或安全模式 | `enco profile <session> <profile>`、`enco safe-mode <on\|off>` |
| 设置、删除或列出密钥（见「密钥」） | `enco secret set <name> [--local]`、`enco secret remove <name> [--local]`、`enco secret list [--json]` |
| 查看或取消定时任务，查看或遗忘记忆（每个节点上是同一份） | `enco schedules [--cancel <id>]`、`enco memory [--forget <id>]` |

### 控制平面

根 Session 的名字、根的归档、登记与记忆由控制平面决定，它与库一起运行在本节点上。`enco status` 的「Control plane」一行写明它在运行（Running）、已停下（Stopped）还是够不着（Out of reach），以及 Space 版本、最新的登记和本节点跟上的登记；`--json` 中是 `node.control_plane`。

`enco serve` 为节点之间的连接打开 UDP 端口：本节点声明了地址时是那个端口，没有声明时由系统分配；开了中继的节点还监听中继的 TCP 端口。只有混合后量子密钥交换、Space 版本相同、并且证明了自己是成员的一方连得上。`enco init` 创立的节点不声明地址，用 `enco node set` 声明（见「加入与连接」）。一个节点在 IPv4 与 IPv6 上各监听一个端口，所以它声明的同一族的地址共用一个端口。「Control plane」之下的 Nodes 逐行列出每个节点声明的地址与中继、本节点与那个中继连没连上，别的节点还写明连没连上与原因，以及它自己说跟到了哪次登记；`--json` 中是 `node.links`、`node.relays` 与 `node.reports`，本节点声明了而没在服务的端口与中继在 `node.unserved`。

- 控制平面不接本节点的命令时，新建根 Session、归档根 Session、登记、设置 Space 的密钥、记住、更正与忘记记忆、让新节点加入与移除节点都会失败并说明原因，已有的 Session 照常运行，记忆照常召回。原因有三种：
  - 本节点的控制平面停下：重启 Enco 之后恢复。
  - 本节点不领导控制平面，又没有连上领导它的节点：连上之后恢复，Nodes 中那个节点的一行写明为什么没连上。
  - 领导控制平面的节点与本节点的 Space 版本不同：两边运行同一版本之后恢复。

  `enco status` 与渠道里的 `/status` 会列出这一情况与原因；`--json` 中是 `needs_attention` 里的 `control_plane_unavailable` 一项。渠道里要新建 Session 的消息这时得到一条回执，不会留到以后处理。
- 不领导控制平面的节点把命令交给领导它的节点。
  - 领导它的节点上控制平面已停下时，命令失败并写明原因，什么都没有发生；在那个节点上重启 Enco 之后恢复。这一项写在那个节点的状态里；本节点连着它、它也回答时，本节点的状态同样把它列进需要关注的条目。
  - 交出去之后 30 秒内没有结果，或等结果时本节点的控制平面停下，结果是未知：这条命令可能已经生效，也可能仍会生效。失败的文字与渠道的回执都会写明这一点。先用 `enco status`、`enco sessions` 或 `enco history` 核实，再决定是否重做。渠道里为一条消息新建 Session 时遇到这种情况，回执还会说明这条消息没有被接收，再发一条即可：同一个会话不会建出两个根。
- 一次登记由提出它的节点先核对，控制平面接受之后，每个节点各自核对一遍再换过去：取来本节点没有的插件字节，装载并自检，再向新在本节点生效的 endpoint 发一次真实的探测请求。
  - 通不过的节点留在原来的登记上，照常运行原来的代码、配置与常驻说明；登记照样成立，提出它的节点没能跟上时，结果里也写明原因。`enco status` 列出本节点停在哪次登记、最新是哪次与原因，下一步按原因给出。
  - 这样的节点在这些时候再试：又有登记被接受（哪个节点提出的都算），本节点的密钥变了，重启时，在本节点回退之前，以及在本节点 `enco apply`（Agent 用 `self_apply`）而没有可登记的改动时。
  - 原因在 home 之外（服务恢复了、又连上了别的节点）时，修好之后再 apply 一次：没有可登记的改动，这次 apply 就只让本节点再试，仍然跟不上时结果里写明原因。查看状态、历史与对比，倒带和新建插件目录只读取登记，不触发再试。
  - 它也可以自己登记修正：这次登记与它还没跟上的那些一起核对，通过就直接跟到最新。只在这个节点上出现的问题，就在这个节点上修。
  - `enco status` 里登记的一栏总是最新的登记，home 也与它比较；本节点落后时，运行的一栏与它不同是因为还没跟上，不另作提醒。常驻说明同样写三栏：运行的一栏是在本节点生效的那一份，也就是它跟到的那次登记留下的。`node/` 下的两项由本节点自己登记，总是按登记读取。
  - 落后的下一步随原因而定：要改 home 的，改好之后登记；缺密钥的，主人设好密钥它就自己再试；要换宿主或重启的，重启时它自己再试；其余的（比如重新连上别的节点）修好之后再 apply 一次。
- 在一个节点上看得到别的节点跟到哪里。每次 `enco status`（Agent 用 `self_status`），本节点向连着的每个节点问一次它自己的情况，各等最多 5 秒；回答只用来显示，不保存。
  - Nodes 里每个别的节点写明它说自己在哪次登记上。连着却没有回答的写明它没有回答；没连上的不问。这两种都写明不知道它运行什么，不显示上次看到的，也不会列进「需要关注」：没有它的条目不等于它没事。
  - 别的节点说自己没能跟上最新的登记、那里有东西没有照登记运行、或它的控制平面停下了，就列进本节点「需要关注」的条目，后面跟着那个节点自己状态里的原话；原话里的 this node 与 this host 指的是那个节点。
  - 下一步是去看那个节点自己的状态，那里列着该怎样做：Agent 用 `self_status` 写明 `node` 就看得到，结果里建议的调用也都写明是在那个节点上做；写不了 `node` 时（例如安全模式），请主人到那个节点上运行 `enco status`。控制平面停下的，请主人在那个节点上重启 Enco。
  - 它说的是它自己运行的那一层，与它自己的状态在这一层列出的条目一条不差：跟到哪次登记、为什么没跟上，被回退、停下或没有照登记运行的插件，仍在另一个宿主出厂代码上的插件，没有照登记运行的 `config.toml`、读不懂的表与无法服务的使用，以及它读而打不开的密钥（只有名字）。它的 home、Session 与渠道不在其中，要看就看那个节点自己的状态。渠道里的 `/status` 不问别的节点。

## 会话、多模态与回溯

### Profile 与上下文组装

每个会话使用的模型、工具范围与组装策略在 `[profile.<名字>]` 中定义（名字为不含 `/` 与空白的一段），可用 `description` 写一句角色用途说明。默认使用宿主自带的 `composer`（空选项），也可以指定 `composer = { plugin = "<名字>", options = {} }`。composer 会声明自己的选项 schema，登记配置时据此校验每个 profile；它只接收已记录的历史、常驻说明与召回的记忆，没有文件或网络权限。安全模式下固定使用二进制内嵌的出厂 composer 与空选项。

默认 composer 用服务商回报的用量衡量上下文的长度，只估算最近一次完成的请求之后新增的部分；拿不到可用的回报时（例如工具变了，或回报来自另一个模型），按整份内容估算。

服务商以超长拒绝请求时，composer 按被拒那份请求的比例缩小后重发给同一个模型：服务说出它数到的数与上限时按两者之比，否则砍一半。同一个服务上的压缩请求也按这次拒绝缩小。切掉的是最早的完整 Round：能压缩就压进摘要，一次压不完就带着上一份摘要接着压，直到放得下，压缩之后至少留下一条消息；不能压缩就这次不带上，原因写进计划，并告诉 Agent 完整的对话仍有记录、可以用 `enco log` 查看。不带上的只能是这次 Run 之前的对话：这次 Run 的工具往来记着已经发生的效果，只能压缩，不能省略；这次 Run 自己就放不下时以 `context.overflow` 失败。每个 Round 至多缩小重发 3 次，仍被拒也以 `context.overflow` 失败。服务实际接受的上限加上输出预留小于配置的窗口时，`/status` 会写明是哪个 endpoint，提示调小它的 `window_tokens`；之后这个 endpoint 回答过比那个上限更长的请求，提示就消失。

压缩阈值可以按 profile 设置，例如 `composer = { plugin = "composer", options = { compact_at = 60 } }`。`compact_at` 是回复模型上下文窗口的百分比，取值 1 到 100，默认 80。压缩后原样保留的最近对话约为阈值的 3/8，默认约占窗口的 30%。安全模式使用默认阈值。

关于主人的偏好与全局规矩写在 `AGENTS.md`，只给 `owner_context` 未关闭的会话；关于某个角色做什么、怎样做写在 `profiles/<名字>.md`，与 `AGENTS.md` 叠加且更具体（`owner_context = false` 的群会话同样生效）。两者与 `config.toml` 一样是登记的意图：Round 读取的是已登记的文本，编辑文件后经 `enco apply`（Agent 用 `self_apply`）登记才生效；登记只是记下文本，不构建也不试用。每个文件至多 64 KiB，更长的无法登记。`profiles/<名字>.md` 的名字必须是这次登记的配置中存在的 profile，否则登记被拒绝并写明是哪个文件，所以删除 profile 与删除它的说明文件要在同一次登记里完成；文件名不是合法 profile 名字的 `.md` 文件让准备登记失败并写明文件名，`profiles/` 中的其他文件不计入。每个会话另有自己的工作目录（新建时为 `workspace/`），文件工具、`message_send` 的相对路径与 `shell_exec` 的默认目录都以它为起点，用 `enco working-dir <session> <path>` 修改：相对路径按执行命令时的当前目录补全；会话在别的节点上时，设置的是那个节点上的目录，只收绝对路径。设置时不检查目录，用到时目录不可用，相关的调用才失败。`enco working-dir` 与 `enco profile` 在接纳时就返回，从会话的下一个 Round 起生效，会话空闲时立即生效；待生效的改变在 `/status` 中立刻可见。

定时提醒由 Agent 用 `schedule_create` 建立，属于建立它的会话，Agent 也只能取消本会话的定时。`enco schedules` 列出未归档会话中仍有效的定时；`enco schedules --cancel <id>` 被接纳后就不再有新的提醒，会话在下一个 Round 边界记下这次取消，空闲时立即记下。

### Session 委派、叫停与归档

Agent 可以用 `session_send(to, text, profile)` 把任务委派给子 Session。例如 `main` 向短名 `research` 委派后，子 Session 的全名为 `main/research`（每段名字不含 `/`、空白或控制字符，且不为 `.` 或 `..`）。新子 Session 从空白历史开始，在后台独立运行，完成后唤醒父 Session，由父核对结果后再决定是否回复你；再次向同一个短名发消息会延续它自己的历史，不再传 `profile`。子 Session 的有效权限取自身 profile 与祖先权限的交集。

`[run]` 中的 `max_depth`（默认 1，根深度为 0）限制最大委派层级，`max_concurrent_children`（默认 4）限制本节点同时运行的子 Session 数，超出时按到达顺序排队等待名额，根 Session 不排队。

你可以用 `enco chat --session main/research` 或渠道中的 `/session main/research` 直接与已有的子 Session 对话（子 Session 只能由父创建，切到不存在的子 Session 会被拒绝）。直接发消息会把它的回复去向切给你，父下次向它发消息时再回到父。

- `enco cancel [--session <name>]` 或 `/cancel`：只停止当前这一个 Run，后台运行的子 Session 不受影响。
- `enco halt [--session <name>]` 或 `/halt [<name>]`（`enco chat` 中输入 `/halt`）：叫停该 Session 及整棵子树，等待工作静止，此前未回答的输入不再回答；之后发消息即可继续。Session 在别的节点上时，由那个节点叫停，命令接纳了就返回。
- `enco archive <name>` 或 `/archive <name>`：单向归档不需要的 Session 及其子树，停止接收输入、叫停工作并释放名字与定时提醒。归档不可恢复，必须给出名字；渠道中不带名字的 `/archive` 只列出可归档的 Session。归档在别的节点上的根 Session 时，命令在归档记下之后就返回，由那个节点停下它；它不在线时，要等它再连上；它已被移除时，归档只释放名字。子 Session 只能在它所在的节点上归档。`enco halt` 与 `enco archive` 的输出形状相同，分别在 `halted` 与 `archived` 之下：在本节点停下的列在 `sessions`，在别的节点上的写明 `holder` 与 `copy`。对已归档的 Session 再叫停或归档会报错，说明它已归档。群聊里的命令只作用于群自己的 Session：可以发不带名字的 `/halt`，按名字叫停与归档在私聊中进行。

`enco status` 按树显示未归档 Session 的 profile、工作目录，与它在做什么：运行、等待名额、正在离开、停止或空闲；`enco sessions` 输出未归档 Session 的 JSON 列表，`enco sessions --archived` 输出已归档的 Session；`enco status --json` 的 `node.sessions` 用同一种 JSON，未归档与已归档的都在其中。一个 Session 与它的根在同一个节点上运行，起初是创建这个根的节点，漫游之后是它去的那个；别的节点各有一份副本，连着时随它推进：在哪个节点上都列得出每个 Session，看得到它的日志、请求、定时与子 Session，`enco chat` 也能跟着看。不在本节点上的，`enco status` 写明它在哪里，没连着时写明本节点的副本停在什么时候；JSON 里写明那个节点（`holder.name`）、它是否已被移除（`holder.removed`）与副本里最后一次提交的时间（`copy.until`）。在本节点上的，JSON 里用 `state` 写它在做什么：`running`，`waiting` 另带排在第几位（`position`），`leaving` 另带去哪个节点（`to`），`stopped` 另带原因（`reason`），或 `idle`；不在本节点上的没有这一项。副本因故障走不下去时，列进需要关注的条目，重启 Enco 之后接着走。在哪个节点上都可以对它发消息、回溯、叫停、压缩、改 profile 与工作目录、取消定时，由它所在的节点处理，附件随消息送到。两个节点没连着时，输入留在接纳它的节点上，连上之后按先后一起送到；命令行在标准错误里（JSON 里是 `note`，等的节点是 `holder`）、渠道在回执里写明它在等哪个节点，`enco status` 把等着的输入列进需要关注的条目，JSON 里是 `held_up`。只有取消当前的 Run 与归档一个子 Session 要在它所在的节点上进行，在别的节点上会失败并写明它在哪里。归档后日志仍保留，可按 ID 用 `enco log --session <id>` 与 `enco inspect --session <id>` 查看；当名字只对应已归档的 Session 时，命令会报错，并列出那些 ID，在哪个节点上都这样回答；归档之后才加入的节点没有它的历史，就不列 ID。

### 用别的节点的文件与命令

Space 里有别的节点时，带主人上下文的 Session 不必搬过去，也能用那里的文件与命令：Agent 在一次工具调用里写上 `node`，这次调用就在那个节点上执行，例如读它的一个文件、跑一条命令、把它的一个文件发给你，或请它登记自己的 `node/`。子 Session 同样可以。对话、工作目录与别的调用都留在原处。

- 在那边执行的调用，用的是那个节点的默认工作目录、home、环境变量与密钥。`enco chat`、渠道的进度卡写明它在哪个节点上，例如 `shell_exec on mac`；`enco log` 里是 `executor`。
- 一份对话里第一次用到一个节点时，那次调用先不执行：那个节点先介绍自己，写明系统与硬件、主目录与默认工作目录、变量，以及它登记的 `node/README.md`，Agent 看过再做一次，因此多用一轮。`enco chat` 里写作 `told what mac is like`。对话压缩或回溯之后看不到这段介绍了，下一次用到时会再介绍一次。
- 两个节点要连着。没有连着，或那边的 Enco 正在启动或停机时，调用失败并写明没有执行。
- 执行途中断开，那边停下这次调用；读文件这类不改动东西的可以再做，其余的记为结果未知，由 Agent 先看一眼再决定。取消或叫停时也是这样。
- 大部分工作都在另一个节点上时，用下面的漫游更合适。安全模式里只能用本节点的，因为修复在本节点上做。

### 漫游

一个根 Session 可以连同它下面的全部子 Session 换到另一个节点上继续，历史、定时与还没有回答的输入都带着走。Space 里有别的节点时，带主人上下文的根 Session 可以自己决定去（`self_roam`）；主人在任何节点上用 `enco roam <session> <node>` 让它去，对着子 Session 提出会失败，要对着它的根。

- 它在树里每个 Session 做完手上的一步之后离开，不打断正在进行的调用，任务到了那边接着做，`max_rounds` 也接着数。途中叫停或回溯，它就不走了；正在离开时用不了 `enco cancel`。
- 到了之后用的是那个节点的文件、环境变量与 `node/README.md`，工作目录换成那里的默认目录，回到原来的节点也不会自动换回。记忆在每个节点上都相同。home 里没有登记的修改留在原来的节点上。渠道账号不跟着走：消息照旧由持有账号的节点收发。
- 走得了要三样都成立：本节点够得着控制平面，两个节点连着，树里每个 Session 的 profile 在那个节点上有可用的回复模型。不成立时它留在原处，写明原因。目标 30 秒内没有收齐它的历史时也留在原处，副本照旧在后台接着跟，稍后再试多半就够了。
- `enco roam` 等到有了结果才返回：走成时退出码为 0，没走成、被叫停或被后来的一次要求取代时以失败写明原因；等得久时在标准错误里写它在等什么。目标已经是它所在的节点时直接成功。
- 离开的请求已经交给控制平面、还不知道结果时，这棵树停着不动，状态里写 leaving for，两个节点因此不会同时执行它。重新够得着控制平面之后，它在其中恰好一个节点上继续；Enco 在这期间重启也一样。根在离开时因故障停下的，整棵树都停下，状态里写 stopped 与原因，重启 Enco 之后接着走。

### 接管

持有一个根 Session 的节点断网、关机，或已从 Space 移除时，主人可以让另一个节点接着它，连同它下面的全部子 Session。在要接着的那个节点上运行 `enco takeover <session>`：它写明 Session 在哪个节点上、本节点的副本停在什么时候，什么都不改；看过之后加上 `--confirm` 才接管。对着子 Session 提出会失败，要对着它的根。

- 它从已经到了这里的最后一项接着做。两次运行都先向连着的每个节点取更新的部分，所以接在够得着的里面最新的一份之后。那时没有做完的 Run 记为中断，不会自己接着做；还没有回答的输入照常回答。环境、工作目录与渠道的变化和漫游一样。
- 原来的节点若还开着，断网期间会照旧做自己的事。重新连上时它立即停下，它多做的不在日志里，由一条输入告诉根 Session：收到与回复了什么，跑了哪些工具、结局如何，主人下过什么命令。原样的记录存成一个文件，路径写在这条输入的末尾。那边新建的子 Session 随之消失；那边改的 profile 与工作目录、取消的定时不会重做，还要的话再说一次。
- 持有它的节点连着时不能接管，用 `enco roam` 让它过来；它在那里因故障停下、走不了时，先停掉那台机器上的 Enco，再接管。
- 接管要够得着控制平面，所以领导控制平面的节点失联时不能接管。
- `enco send --wait` 等的输入若在原来的节点上已经收下、还没有结局就被接管，返回时写明 Session 现在在哪个节点上，没有结局。

### 文件与图片

聊天里发来的附件和 `enco send --file <path>` 附上的文件都会存进 Enco 的库，交给 Agent。`--file` 可以重复使用，也可以不附文字，例如 `enco send --file report.pdf` 或 `enco send --file photo.png`。没有附上文件时，文字不能为空，也不能只有空白，否则命令写明原因，什么都不发。

附件是否作为图片保存，由文件的字节决定：PNG、JPEG 或 WebP，且不超过 10 MiB。补全 endpoint 默认只接受文本，开启 `accepts = ["image"]` 后，composer 可以把图片随请求发送，单次请求的图片合计上限为 32 MiB。

其余文件，包括 PDF、语音、视频、超过 10 MiB 的照片、HEIC 和 GIF，Enco 把名字、大小和本地路径交给 Agent，由它用工具读取、转换格式或缩小。名字取聊天协议给出的文件名，没有时写它是什么，例如 `voice message`；CLI 用本地文件名。

从聊天里取回的文件最大 32 MiB，Telegram 另限 20 MB，QQ 约 24 MiB。位置、投票、卡片等不是文件的内容只保留说明；超出上限或取不回的附件，Agent 会看到原因。群聊开启 `/everyone on` 后，群成员发来的文件同样收下。

执行任务期间，Agent 可以通过 `message_send` 主动向你汇报进度或发送文件（支持 Markdown `text`、上限 50 MB 的单个 `file` 路径，或两者一起发），发送目标跟随当前会话的回复去向。Telegram 会直接展示受支持的媒体或发送原文件，`enco chat` 则打印本地文件路径；投递失败会在 `self_status` 中报告。

### 会话状态与压缩

Telegram、Discord 与 QQ 中，主人可以用 `/status` 查看当前会话的 Session、profile、工作目录和运行状态，以及最近一次回复请求回报的上下文用量与缓存命中率。用量对应那次请求，之后发生过压缩时会注明；还没有请求时也会直说。这个 Session 在别的节点上时，写的是它在哪里，没连着时再写明本节点的副本停在什么时候，不写模型与运行状态：它们只有那个节点说得准。私聊里还显示 Enco 的版本与需要处理的情况。

`/compact` 要求在下一个 Run 开始时先压缩对话，不打断正在运行的 Run，也不取代此前未处理的输入。没有可以压缩的内容时，回执会直说。

会话命令（`/status`、`/compact`、`/clear`、`/cancel` 与不带名字的 `/halt`）作用于这个会话里普通消息所去的 Session，群里就是群自己的 Session，其他人发的命令不生效。原来的 Session 已归档时，回执先说明会话现在去哪个 Session；会话还没有 Session 时，命令不会新建，回执说明发第一条消息才会建立。

### 对话回溯

聊歪了或者想换个方向重来时，可以在 Telegram 里回复那条消息发送 `/backtrack`，在 Discord 消息右键菜单里点击 **Backtrack here**，或者先用 `enco log` 查到条目的 `pos` 再执行 `enco backtrack <epoch>:<seq>`。对话会直接从那条消息往后接；如果退回的是你自己的消息，Agent 会重新回答一次。后面的消息仍留在日志里，随时可以再跳回去。回溯只移动对话位置，不会撤销文件、记忆、定时或插件的修改，系统也会把这一点明确告诉 Agent。

在 Telegram、Discord 与 QQ 里，`/clear` 将当前对话回溯到开头，下一条消息从空白对话重新开始。正在运行的 Run 随之停下，此前未处理的输入不再回答。Session 的名字、profile、工作目录和子 Session 不变，记忆也保留。原记录仍在日志中，对清空前 Agent 的最后一条回复使用 `/backtrack`，即可回到清空之前。

## 接入 Telegram、Discord 与 QQ

出厂的 `telegram`、`discord` 与 `onebot` 插件以纯函数映射器运行，宿主持有 HTTP 与 WebSocket 连接、定时器及凭证。

### Telegram

取消配置示例中 `[channel.telegram]` 段的注释，把 `owner` 设为你自己的用户 ID 字符串，`nodes` 写运行它的节点（`enco init` 生成的模板里已经是本节点的名字），并用 `enco secret set` 设好 `secrets` 指名的 token（见「密钥」）。文件与图片会连同说明文字进入同一条消息，取不回的附件会把原因告知 Agent。私聊支持 `/session` 切换会话、`/cancel` 停止当前 Run、`/halt [<name>]` 叫停子树、`/archive <name>` 归档子树、回复消息发送 `/backtrack` 回溯。命令菜单自动注册，其中的 `/status`、`/compact` 与 `/clear`（见「会话状态与压缩」）群里也可用。

在 @BotFather 中开启私聊话题（Threaded Mode）后，每个私聊话题会自动建立一个带主人上下文的根 Session，名字取自话题标题，空白与 `/` 换成 `-`；重名时依次加 `-2`、`-3`；取不到标题时（例如开启之前就有的话题），名字用连接名加会话 ID。没有话题的私聊仍挂到 `main`，公开群的论坛话题则各自建立群 Session。话题里也可以用 `/session` 改绑已有的 Session。

### Discord

取消示例配置中 `[channel.discord]` 段的注释，`nodes` 写运行它的节点：

1. 在 [Discord 开发者后台](https://discord.com/developers/applications)创建应用与 bot，在 Bot 页面打开 **Message Content Intent**，并用 `enco secret set DISCORD_BOT_TOKEN` 设好 bot 的 token。
2. 在 Discord 设置中启用开发者模式，复制你的用户 ID 填入 `owner`。
3. 邀请 bot 时勾选 `bot` 与 `applications.commands` 作用域，为它要服务的频道开启查看频道、发送消息、在线程中发送消息、读取消息历史、附加文件与嵌入链接权限；要显示子 Session，还需创建公开子区与管理子区的权限。

私聊要求你与 bot 至少同在一个服务器里；bot 能读到的频道消息会进入映射记录，只开放必要的频道即可。Discord 使用原生 `/session`（私聊与声明为私有的服务器）、`/cancel`、`/halt`、`/archive`、`/everyone`（仅服务器）斜杠命令与消息右键菜单中的 **Backtrack here**。原生菜单还有 `/status`、`/compact` 与 `/clear`（见「会话状态与压缩」），私信与服务器频道都可用。命令与按钮回执只有操作者自己可见，在普通消息里手打斜杠命令不会触发它。

在 `[channel.discord]` 中设 `private_realms = ["<服务器 ID>"]`，可以声明只属于主人的服务器。其中的频道与子区各自建立带主人上下文的根 Session，名字取自频道或子区名。主人可以直接说话，使用 `/session`、`/archive` 与按名字 `/halt`；未声明的服务器按公开群处理。

### QQ（OneBot v11）

QQ 个人号通过主人自行部署的 [SnowLuma](https://github.com/SnowLuma/SnowLuma) 接入。此接入方式非腾讯官方支持，请使用小号，账号可能被风控或封禁。

1. 部署 SnowLuma 并在 QQ 客户端扫码登录小号。在 SnowLuma 的 HTTP 服务上打开 `enableWebSocket`，设置 `accessToken`，将 `messageFormat` 设为 `array`；HTTP 动作和 `/event` WebSocket 使用同一个端口。
2. 用 `enco secret set ONEBOT_ACCESS_TOKEN` 设好密钥，值与该 HTTP 服务的 `accessToken` 相同。
3. 配置连接，`owner` 填主人的 QQ 号，`nodes` 写运行它的节点：

```toml
[channel.qq]
plugin = "onebot"
base_url = "http://127.0.0.1:3000"
owner = "123456789"
nodes = ["my-node"]
secrets = { access_token = "ONEBOT_ACCESS_TOKEN" }
context = 0
# group_profile = "group"
```

`base_url` 使用实际启用 WebSocket 的 HTTP 服务地址。SnowLuma 与 Enco 部署在同一台机器时，只监听本机地址。启用群聊时，按下文配置独立的 `group_profile`。

私聊使用文字命令 `/session`、`/cancel`、`/halt [<name>]`、`/archive <name>`、`/backtrack`；群里发送 `/everyone on|off` 开关成员提问。私聊和群里都可以用 `/status`、`/compact` 与 `/clear`（见「会话状态与压缩」）。引用一条消息并发送 `/backtrack` 即可回溯。普通群消息以 @ bot 为准；QQ 引用回复通常附带 @，手动删除它之后就不触发提问。其他人的命令静默忽略，带附件的文字按普通消息处理。

回复以 Markdown 原文发送，长文字分段，图片随文字发送，其他文件单独上传。发送节奏由 `onebot` 插件给出，初始最短间隔 1.5 秒，再增加至多 1.5 秒随机延迟。Run 进行时，手机 QQ 私聊显示可能短暂间断的「正在输入」；Mac QQ 与群聊不显示，取消使用 `/cancel`。

Enco 停止或重连期间发来的 QQ 消息需要重发。SnowLuma 尚未就绪或 QQ 掉线后重新登录时，渠道会自动重试连接；最近的打开失败可在 `enco status` 查看。

### 回复与转发的内容

Telegram、Discord 与 QQ 的回复和转发会连同提问记录。Agent 看到原发送者、协议给出的时间、正文和附件；只有引用或转发、没有附言的消息也能作为输入。引用内容作为对话材料呈现，其中的 `/cancel` 等文字不会成为转发者的命令。

Telegram 与 Discord 使用消息里自带的引用内容。QQ 会读取 SnowLuma 保存的原消息与合并转发，嵌套转发在一次读取的请求范围内展开，其余内容注明未展开；部署前没有保存的消息可能取不到。Discord 已删除或没有随事件提供的引用同样会写明原因。取不到引用或某一部分内容格式不符时，其余输入照常处理。

群里的触发规则保持不变：提问须按该渠道的方式发给 bot。Telegram 转发中的 @ 不算对 bot 的提及；群里的纯转发作为前文，私聊里作为输入。引用消息里的文件与图片同样取回并保存。前文中的引用只带协议已经给出的内容，不另外请求附件或历史消息。Telegram 的局部引用与跨对话回复尚未接入。

提及尽量显示名字，提问开头用于呼叫 bot 的 @ 会省去，所以只 @ bot、没有文字、附件或引用的消息不会触发回复；被引用的消息保留其中的 @。QQ 的提及仍用号码，系统表情按随插件保存的表显示名字，未收录的保留编号。

### 实时进度

任务运行期间，进度显示耗时，以及最近五个工具的名字、必填参数的值与结局。Telegram 私聊在等回复时用带停止按钮的草稿显示进度，按下即可取消当前 Run，回复送达后草稿消失；沉默结束不留消息，草稿最多再保留 30 秒。Telegram 群与 Discord 使用带 `Cancel` 按钮的进度卡，同时显示「正在输入」，回复送达后删除卡片。渠道状态以及最近失败或未知的投递都可以在 `enco status` 中查看。

### 子会话与接手

父 Session 在渠道中委派工作后，连接会在父会话旁为开始运行的子 Session 建立话题（Telegram 私聊）或公开子区（Discord 频道）。子 Session 的进度静默显示在那里，不穿插到父的对话中；Run 结束后，进度卡改写成一行尾声：结局、用时、Round 数与回复的第一行，回复没有发出时注明 `not sent`。父在建不了子会话的地方时（例如 Discord 的私信、子区或论坛帖子），子 Session 不在渠道中显示。

在子话题或子区里直接说话就是接手它，回复会留在那里；父之后再派任务时，回复回到父，进度仍显示在子会话。子会话里的 `/cancel` 取消该 Session 当前的 Run，不带名字的 `/halt` 叫停它的子树。

归档子 Session 会自动删除 Telegram 中的子话题（包括消息），或归档并锁定 Discord 中的子区；过程仍可用 `enco log` 查看。主人自己开的会话不会被删除，用 `/session` 改绑给别的 Session 的子会话也不会。连接配置设 `show_children = false` 可关闭自动建立新的子会话，已经建立的照常显示到归档；也可以直接删掉某个子话题，使它不再显示、不再重建。

### 群聊与服务器频道隔离

公开群聊和未声明为私有的服务器需要在连接上配置 `group_profile`，每个群、频道或话题各有一个 Session。不配时只服务私聊与 `private_realms` 中声明的服务器。

为了把群聊机器人与私人助理隔开，`group_profile` 必须设置 `owner_context = false`，并显式列出不含记忆工具的工具白名单（文件与 shell 工具仍可能读到机器上的私人文件，只开放结果适合在群里分享的工具即可；示例配置使用网页工具并设 `requires_lifeline = false`）。

默认只有主人对 bot 说话才会驱动群会话，发送 `/everyone on` 可向其他群成员开放提问，`/everyone off` 恢复默认，成员提问会保留各自的身份。设置 `context = N` 会在提问时附带最多 N 条前文消息作为引用，设为零则不带（Telegram 需在 BotFather 中关闭隐私模式或把 bot 设为群管理员才能收到普通群消息）。

## 开发与管理插件

每个插件放在 `plugins/<名字>/` 下，是以 `../../sdk` 为路径依赖的独立 Cargo 工作区，由目录自己的 `.gitignore` 决定哪些文件计入源码，不需要 Git。运行 `enco plugin scaffold <名字>` 可以生成新的工具插件骨架；如果传入的是 `composer` 这类出厂插件名，则会导出它随宿主分发的源码，从下一次 apply 起用这个目录接管出厂代码，删掉目录再 apply 就回到出厂版本。删除自己的插件时，把目录和 `config.toml` 里点名它的部分（它的 `[plugin.<名字>]`，以及用到它的 endpoint 等）一起删掉再 apply，只删目录会被拒绝。改名用 `enco plugin rename <名字> <新名字>`：登记的名字、插件目录与 `config.toml` 里点名它的部分一起换成新名字，注释与排版不变，不用先自己挪目录或改配置，已经挪了或改了也照样成立；还没登记的修改都留着，照旧等下一次 apply。出厂插件不能改名，接管了的也一样。升级后 Enco 读不懂已登记的 `config.toml` 里某张表时，改名与删除都会被拒绝，并指出是哪张表：改名要先修好它并 apply，删除可以和修复一起 apply。

没有被目录接管的出厂插件跟随宿主：每个节点运行它自己宿主内嵌的那一份。换一个出厂代码不同的宿主重启时，Enco 在本节点把这些插件换到新宿主的出厂代码上，不产生登记，历史里也不多一条；空设置的直接换，带设置的先试用，试用失败就回到原来那一份并通知 Agent，之后不再重试。新代码与正在运行的配置不相容时不换，`enco status` 写明原因，下一次登记或重启时再判断。`enco status` 的表里写明运行的是不是本宿主的出厂代码。`enco rollback` 不退回换宿主：要回到原来的出厂代码就换回原来的宿主，新的出厂代码不合用时用 `enco plugin scaffold <名字>` 接管这个插件。宿主新带来的出厂插件名在启动时自动登记，被拒绝时留在状态里，下一次 apply 带上它。

改好插件源码、`config.toml` 或常驻说明后，执行 `enco apply --reason "说明修改意图"`，把本 home 发生变化的意图一次性构建并登记入库（主人可以省略理由，Agent 调用 `self_apply` 时必填）。多节点下，别的节点的登记会自动写进本节点的 home，但不写 `node/`，也不写有未登记修改的路径；只有插件改名例外：整个目录连同其中未登记的修改一起移到新名字下，`config.toml` 里点名它的地方也换成新名字，其余未登记的修改不动。有未登记修改的路径若也被别的节点的登记改过，`enco apply` 只登记 `node/` 下的修改，并指出是哪次登记、哪个节点改的：先用 `enco rewind --overwrite <最新登记编号> <路径>` 把它写回最新登记，再重做修改。重启服务会直接恢复已登记的状态。

登记的内容要原样送到别的节点，所以每一项有上限：一个源码文件、`config.toml` 与建出的组件各自不超过 16,711,680 字节（16 MiB 减 64 KiB）。超过时 apply 失败并指出是哪一项；不属于源码的大文件用插件目录自己的 `.gitignore` 排除。插件在哪个节点构建，登记里就记下那个节点的 SDK：别的节点运行同一份字节，不重新构建；只有登记里的 SDK 与本宿主的不同时，`enco status` 在登记的一栏标出 `another SDK`，下一次 apply 把它重新构建。

已接纳的源码、配置与常驻说明保存在 Enco 自己的库里。`enco history` 列出历次登记，每一条写明出自哪个节点、由谁发起；Agent 发起的带着它当时所在 Session 的名字。`enco history --to <登记编号>` 查看单次改动，`enco history --to home` 查看手头还没登记的修改。想把文件退回某次登记时的状态，运行 `enco rewind [--overwrite] <登记编号> [config.toml | AGENTS.md | profiles/<名字>.md | plugins/<名字> ...]`，核对文件后再 apply；撤销对常驻说明的修改也是这样。不指定路径时只还原那次登记之后改过的单元，指定路径时只还原列出的单元；无论是否指定路径，默认都拒绝覆盖未登记的修改，传入 `--overwrite`（`self_rewind` 为 `"overwrite": true`）才允许覆盖；从没登记过的文件或插件目录，指明路径并加上它就从 home 删掉（被忽略的文件与 `.git` 始终保留，含忽略文件的目录不会被删除）。改名不随之还原：插件保持当前名字，写回的 `config.toml` 也用当前名字点它们。Agent 通过 `self_history` 与 `self_rewind` 使用同一入口。

别的节点登记的源码与 `config.toml` 原文，本节点对比或倒带时先比地址，只向别的节点取有差异的清单与文件，取来之后留在本节点。本节点不等没连上的节点：取不到时，对比在那个单元写明原因，倒带什么都不写；有节点没有回答的，原因里写明是哪些，倒带的下一步是与它重新连上之后重做。

如果只是线上出了问题想立刻恢复运行状态，`enco rollback` 可以按登记把仍在生效的部分直接退回去，不需要重新走 Cargo 构建或模型调用；它不退回常驻说明，也不退回 `node/` 的登记。本节点一次跟过了几次登记时（别的节点接连登记，或本节点离线了一阵），这几次是一起生效的，回退也一起撤掉：结果里的 `since` 是回到的那一次，`registration` 是撤掉的最后一次。只改了常驻说明的登记因此不是它的对象：这时它退回的是更早一次代码、名字或配置仍在生效的登记，结果里写明是哪一次。

回退只改变本节点运行什么，已登记的代码与设置不变。所以一个插件的代码回退过之后（试用失败自动回退，或 `enco rollback`），只改它的 `[plugin.<名字>]` 再 apply，新设置配的是已登记的那份代码，它会被带回来重新试用；反过来，`enco rollback` 退回过设置之后只改代码，新代码配的是已登记的那份设置。想留住回退的结果，先用 `enco rewind <登记编号> plugins/<名字>` 或 `config.toml` 把退掉的那一份改回去，再连同别的修改一起 apply。

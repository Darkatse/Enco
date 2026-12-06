# 公理设计分析

> 用 MIT 公理设计（Axiomatic Design）检查 Enco 的功能需求与设计参数是否相互独立：整体、kernel、host 与插件各分解一层，检查设计矩阵是否为下三角。需要对齐的结论进入 M45 及之后里程碑计划的「对齐的判断」，本文随相关计划归档。代码位置以 main 的 `915daec` 为准；Space 部分以 [M45-Questions.md](M45-Questions.md) 的草稿为准，那部分只有设计，还没有代码。

## 结论

1. 顶层设计矩阵只有一个上三角元：演进的试用证据来自执行。这是自我修改系统固有的反馈环，静态矩阵里消不掉。Round 边界把它按时间解开：第 t 轮的结局只改变第 t+1 轮钉住的视图，Round 内只剩两种有界的反馈。
2. 自我修改与漫游在单机代码里互不影响，因为漫游退化成了恒等。总纲把两者看成同一个问题，让它们共用 Log、Round 边界与由登记推出的身份；矩阵仍是三角，这是允许的集成，也是这套设计最优雅的地方。
3. Space 会暴露八个此前被单机掩盖的非对角元。M45 的问题 4、5、6、14、16、17 各对应其中一个，根因相同：节点上影响行为的输入，除了期望状态，还有第三种来源。建议用一条总规则一次消去（建议 1）。
4. kernel 内部按执行顺序是下三角，唯一与演进双向耦合的一处是注册表的锁串行化了 Session 的输入接纳（建议 3）。host 有三个上三角元，另有三处事实放错了归属者（建议 6）。插件与 WIT 几乎是对角阵，是全系统最干净的一层。

## 方法

- 客户需求（CN）是主人想要的东西；功能需求（FR）是彼此独立的最小一组功能；设计参数（DP）是满足 FR 的手段；约束（C）划定可行域，不是 FR。
- 独立公理：保持 FR 之间的独立。设计方程为 {FR} = [A]{DP}。[A] 是对角阵时，设计非耦合；经过排序成为下三角时，设计解耦，DP 必须按这个顺序确定；其余情况是耦合。
- 推论 3（物理部件的集成）：只要 FR 仍能各自满足，多个 DP 可以集成在一个部件里。
- 信息公理：满足独立公理的方案中，选成功概率最高、信息量最小的那个。
- 时间：Suh 的复杂性理论把状态随时间漂移、越来越难预测的系统称为时变的组合复杂性。对策是引入功能周期，每个周期重新初始化一次，使它变成周期复杂性。
- 分解按 zigzag 进行：每一层的 FR 只从上一层选定的 DP 推出。
- 记号：X 为强依赖，x 为弱依赖（存在但有界），0 为无依赖，**加粗**的是上三角元。矩阵的列按建议的确定顺序排列。

参考：N. P. Suh, *The Principles of Design* (1990)；*Axiomatic Design: Advances and Applications* (2001)；*Complexity: Theory and Applications* (2005)。

## 需求与约束

客户需求：

- **CN1**：只服务一位主人的私人 Agent，长期在线，有个人化的长期记忆。
- **CN2**：内核精简、可扩展，适配器都以插件提供；性能好，能从 VPS 移植到手机。
- **CN3**：Agent 优先。Agent 能改扩展的代码、重新编译、热替换，失败可以回滚。
- **CN4**：Agent 能在节点网络之间漫游。
- **CN5**：正式路径上的修改或迁移，不能破坏 Agent 与主人修复它的能力。这是总纲唯一不可妥协的要求。

约束：

- **C1**：单一主人的信任模型。
- **C2**：一致性偏 CP，宁可暂时不可用，也不出现两个执行者。
- **C3**：宿主切换须经主人确认；自主权限以后显式开通。
- **C4**：Rust 与 Wasm Component Model；正确性极难的地基使用成熟库。
- **C5**：Agent 拥有 shell，所以保证只覆盖正式路径。

CN5 既约束其他 FR，又需要自己的 DP（恢复阶梯），所以作为 FR5 列出。

## 顶层

| FR | DP | 位置 |
|---|---|---|
| FR1 执行：把输入变成可解释的请求、效果与回复 | DP1 Session actor 的 Run/Round/Attempt；composer 冻结计划 | kernel `session` `run` `round` `attempt` `dispatch` `plan` |
| FR2 演进：Agent 修改自身能力，经验证后生效，可以撤销 | DP2 代际注册表：登记 → 试用 → 健康或回退，视图经 `watch` 发布 | kernel `registry/`、host `development/`、`enco-wasm` |
| FR3 延续：工作跨越崩溃、换代码与换机器继续 | DP3 追加式 Log、Round 边界、Binding(node, epoch)；恢复是 Log 的纯函数 | core 的 `Entry` `LogPos` `Binding`，kernel `recovery` `transcript` |
| FR4 接入：外部内容只在一处翻译 | DP4 WIT、零导入的映射器、宿主持有的传输与凭证 | `sdk/wit`、`enco-wasm`、host 的传输 |
| FR5 保底：任何正式变化之后仍能修复 | DP5 恢复阶梯：回退目标 → 出厂代码 → 安全模式与救生集 → 主人的原生入口 | kernel `registry/activation` `registry/health`、`round.rs:383` 的 `safe_mode`、host 的 `LIFELINE` |
| FR6 可读：Agent 能看到能力、源码、代际、失败与下一步 | DP6 由事实生成的文档：手册投影、status 的 Attention 与 Step | `enco-manual`、host `status/` 与 `development/render/` |

### 设计矩阵

|  | DP4 契约 | DP3 Log | DP2 注册表 | DP5 恢复 | DP6 文档 | DP1 执行 |
|---|---|---|---|---|---|---|
| FR4 接入 | X | 0 | 0 | 0 | 0 | 0 |
| FR3 延续 | 0 | X | 0 | 0 | 0 | 0 |
| FR2 演进 | X | x¹ | X | 0 | 0 | **X** |
| FR5 保底 | 0 | X | X | X | 0 | 0 |
| FR6 可读 | X | 0 | X | 0 | X | 0 |
| FR1 执行 | X | X | X | X | x | X |

¹ 单机时为 0：注册表的事实不在 Log 里。Space 中登记的全序来自控制平面，这一项仍在下三角。

- **FR3 在 DP2 上为 0。** 已记录的请求只解析记录，不重新组装（`plan::resolve`）；恢复是 Log 的纯函数（`recovery::recover`）；此后的 Round 重新钉住能力快照。所以延续不依赖演进，崩溃、换代码与换机器才能走同一条路。
- **FR4 在 DP2 上为 0。** 哪一份映射器在运行，是演进的事；翻译本身由契约固定。
- **FR5 在 DP1 上为 0。** 是否处于安全模式，由主人的开关与本 Run 的 Log 经纯函数求出（`round.rs:383`），这个函数归入 DP5。
- **上三角元 FR2 ← DP1。** 试用的晋升与回退，要靠执行中的调用提供证据。上报点有六处：`dispatch.rs:163`、`attempt.rs:167,193,219`、`round.rs:297`（composer 绑定）、`enco-host/src/memory.rs:384`、`enco-host/src/channel/health.rs:21`，以及登记时的 probe（`registry/registration.rs:102`）。

### 反馈环与 Round 边界

执行读取注册表的视图，注册表的健康又来自执行。静态地看，{FR1, FR2} × {DP1, DP2} 是一个耦合块；自我修改的系统本来就是这样。

Round 边界是这个系统的功能周期：Round 开始时钉住视图，本轮的结局只影响下一个 Round 钉住的视图；安全模式按 Run 复位，是第二层周期。按周期展开之后，每一步的矩阵都是下三角。

Round 内只剩两种反馈，都有界：

- 工具代际在试用中失败之后，本 Round 对它的后续调用明确失败（`dispatch.rs:305`）。能力只会减少，不会换成别的实现，模型看到的世界不变。
- Provider 代际按 Attempt 选取，自动回退之后，下一次 Attempt 用回退后的代码。换掉的只是编码器，请求已经冻结在计划里。

所以 Round 边界不只是一个工程细节：执行、演进与延续三者之间的耦合，正是靠这一个设计参数按时间解开的。

## 演进与延续

### 单机

单机时 Binding 恒指向本节点、epoch 恒为 1，漫游是恒等，两个维度自然独立。总纲把它们看成同一个问题（"脚下的代码、机器或进程变化时，工作怎样安全地继续"），共用 DP3 与由登记推出的身份。按推论 3 这是允许的集成：矩阵仍是三角，两种变化还因此走同一条恢复路径。

### Space 暴露的非对角元

| 非对角元 | 单机为什么看不见 | Space 中的症状 | 对应 |
|---|---|---|---|
| 登记的参照 ← 本节点 home | home 总从最新登记出发 | 落后的 home 悄悄撤掉别处的登记 | 问题 4 |
| 准入 ← 本节点的运行状态与环境 | 运行与期望一致，环境只有一份 | 在 A 准入通过，在 B 破坏接线；两个节点打开同一个渠道账号 | 问题 5、15 |
| 出厂跟随 ← 本节点的宿主版本 | 只有一个宿主 | 版本不同的宿主重启时来回翻转 | 问题 6 |
| 行为 ← 本节点的常驻说明文件 | 只有一份文件 | Session 漫游之后说明变了；修复不能处处生效 | 问题 14 |
| 行为 ← 进程环境（密钥、PATH） | 只有一个进程 | 新节点得不到同一套能力；换密钥要重启 | 问题 16、17 |
| 配置的健康 ← 登记者的环境 | 登记者就是运行者 | 在 B 上不可达的 endpoint，在 B 上既不试用也不回退 | 未覆盖，建议 2 |
| 演进的可用性 ← 控制平面的多数派 | 永远可用 | 离线节点不能登记修复 | 问题 9 作为 CP 的代价接受，建议 5 |
| 延续中的自我修改 ← 草稿所在的节点 | 不漫游 | Agent 漫游走了，草稿留在原节点 | 问题 4 留给 M46，建议 4 |

### 根因与总规则

前五个非对角元的根因相同：节点上影响行为的输入，除了期望状态，还有第三种来源，即本节点的文件、进程环境或运行状态。这正是"运行中的行为 ⟺ 已登记的代际"今天的两个例外：常驻说明每个 Round 从本节点的文件读取（`enco-kernel/src/kernel.rs:29,31`），密钥与子进程的环境从进程环境读取（`enco-wasm/src/credentials.rs:205`，`tools/shell.rs` 原样继承）。

建议的总规则：

> 节点上影响行为的输入只有两种：Space 的期望状态，以及期望状态中用 `nodes` 写明的节点环境。节点的运行 = reconcile(期望状态, 本节点的观察)。

按矩阵看，控制平面先定，每个节点的 DP 都是它与本节点观察的函数，所以是下三角。问题 1 中"本地事实是控制平面状态的函数"是同一条规则在库上的应用。各问题是它的推论：

- 问题 4：home 中没有草稿的单元等于最新登记；有草稿的单元以自己的基准参与登记。
- 问题 5：准入对期望状态求出，按每个节点会打开的那组东西分别求；节点的环境由节点报告。
- 问题 6：出厂跟随只由比意图中记录的宿主更新的宿主发起，较旧的宿主按哈希拉取或机械恢复。
- 问题 14：常驻说明与角色说明并入意图。
- 问题 16、17：密钥进密钥库，普通设置与子进程的环境写进配置。

这条规则把代际不变式从节点提升到 Space，同时消去它今天的两个例外。后三个非对角元另有原因，分别见建议 2、5、4。

## kernel

### 执行

| FR | DP | 位置 |
|---|---|---|
| 1.1 接纳输入：每个 Event 恰好一次到达它的归属者 | Inbox 唯一的写入函数，Event ID 去重，`Kernel::accept` 单一入口 | `kernel/input.rs`、Store 的 `accept` |
| 1.2 采集上下文事实 | ContextSource 端口（常驻说明、记忆），`transcript::conversation` | `round/context.rs` |
| 1.3 选择目标 | `Selection`：组合是否用尽、测出的用量、被拒的计划都从 Log 求出 | `round/selection.rs` |
| 1.4 组装请求 | composer，零导入的纯函数插件 | `ports/composer.rs`、`plugins/composer` |
| 1.5 校验并冻结请求 | 计划绑定；`PlanWrite` 与 `AttemptStarted` 在同一事务提交 | `plan.rs` |
| 1.6 调用模型并结算 | Attempt：重试、换 endpoint、超长之后缩小 | `attempt.rs` |
| 1.7 分派工具并如实结算 | 分批执行，Started 先于效果，按 `effect` 分类 | `dispatch.rs` |
| 1.8 交付 | `Event::reply_destination` 与 `DeliveryProjection` | core 的 `event` `delivery` |
| 1.9 委派与叫停 | `Commit.deliveries`、`halt_subtree`、`ChildSlots` | `session/commit.rs`、`subtree.rs`、`child_slots.rs` |
| 1.10 定时 | `ScheduleFold`、Scheduler、`EventId::reminder` | core 的 `schedule`、`scheduler.rs` |

|  | 1.1 | 1.2 | 1.3 | 1.4 | 1.5 | 1.6 | 1.7 | 1.8 | 1.9 | 1.10 |
|---|---|---|---|---|---|---|---|---|---|---|
| 1.1 | X | | | | | | | | | |
| 1.2 | x | X | | | | | | | | |
| 1.3 | | | X | | | | | | | |
| 1.4 | | X | X | X | | | | | | |
| 1.5 | | | x | X | X | | | | | |
| 1.6 | | | X | | X | X | | | | |
| 1.7 | | | | | X | | X | | | |
| 1.8 | | | | | | x | x | X | | |
| 1.9 | X | | | | | | X | | X | |
| 1.10 | X | | | | | | x | | | X |

空格为 0。每一行还依赖顶层的 DP2（钉住的视图）与 DP3（Log），它们在顶层矩阵中位于左侧。

- **下三角。** 1.2 读取最新输入来召回记忆；1.5 核对目标是否接受图片；1.9 与 1.10 经 Inbox 唯一的写入函数投递，并按工具调用结算。
- **组装与 Attempt 之间有一个循环**：失败的组合换下一个候选，超长拒绝之后重新组装。这个循环在每次迭代内是三角的，并且由结构终止：压缩止于对话可见的 Round 结束，组合在本 Run 中用尽，超长重发有上限（`limits::MAX_OVERFLOW_RESENDS`）。
- **1.4、1.5、1.6 三者对角分工**：策略在 composer，正确性在内核，线上格式在 Provider。`ComposeInput` 与 WIT 的 `compose-input` 逐字段对应，由编译器守住。

### 演进

| FR | DP | 位置 |
|---|---|---|
| 2.1 捕获意图：home 相对已登记意图的全部变化 | 目录的值（`FileTree`）与 `HomeComparison` | host `development/intent.rs`、`development/home.rs`、`development/tree/` |
| 2.2 构建 | 固定的工具链；构建记录以（目录的值, SDK）为复用键 | host `development/build.rs`、`development/cache.rs` |
| 2.3 校验与准入 | 在提交者的锁外加载、求出声明、probe、对新出现的使用发真实调用 | kernel `registry/registration/prepare.rs`、`admission.rs`、`wiring.rs`、`probe.rs` |
| 2.4 提交与发布 | 唯一的提交者核对前提，`Store::register`，经 `watch` 发布 | `registry/registration/commit.rs`、`Registry::subscribe` |
| 2.5 生效 | 各组件在自己的边界跟随视图：Round、渠道 supervisor、记忆、手册 | 各组件 |
| 2.6 试用与自动回退 | 只统计可归因的失败；候选为回退目标，然后是出厂代码 | `registry/health.rs`、`registry/activation.rs` |
| 2.7 撤销与历史 | 把意图倒带到某次登记，再登记一次 | host `development/rewind.rs`、kernel `registry/history.rs` |
| 2.8 报告 | 运行、已登记与 home 三层的差异 | kernel `registry/status.rs`，host `status/` |

|  | 2.1 | 2.2 | 2.3 | 2.4 | 2.5 | 2.6 | 2.7 | 2.8 |
|---|---|---|---|---|---|---|---|---|
| 2.1 | X | | | x² | | | | **x³** |
| 2.2 | X | X | | | | | | |
| 2.3 | | X | X | | | | | |
| 2.4 | | | X | X | | | | |
| 2.5 | | | | X | X | | | |
| 2.6 | | | | | X | X | | |
| 2.7 | | | | x² | | | X | **x³** |
| 2.8 | X | | | X | | X | | X |

² 读取的是此前的登记已经提交的意图。按时间展开之后在下三角，所以不加粗。
³ host 的模块环：`development` 的错误与历史用 `status` 的类型写下一步（`development/error/next.rs:7`、`development/history.rs:7`），而 `status` 又引用 `development` 的类型（`status/next.rs:5`、`status/situation.rs:6`）。见 host 一节。

2.6 还依赖顶层的 DP1：试用证据来自执行，这就是顶层那个唯一的上三角元。

### 执行与演进的双向耦合

**现状**：注册表用自己的锁串行化两类读取与登记。`Registry::session_view`（`registry/configuration.rs:245`）在锁内读 Session 的谱系；`Registry::accept_naming`（`:259`，由 `kernel/input.rs:244` 调用）在锁内接纳命名 profile 的输入。所以单机能保证"在用的 profile 不会被删"。

**问题**：多节点专题「可变事实放在检查它的不变式所在之处」已经写明这不是不变式：跨节点时，登记"只对着登记者此刻看得到的事实检查；分区另一侧新建的使用，由 Round 开始时解析失败来报告"。所以单机反而强于分布式，违背"单机是分布式的退化形式"。它还是 kernel 内执行与演进唯一的双向依赖：FR1.1 依赖注册表的锁，FR2.3 依赖 Session 的视图。

处理见建议 3。

### 体量

registry 有 4718 行，占 kernel 非测试代码 12561 行的 38%；M45 还会加入控制平面的纯函数。这样一来，执行、演进与 Space 三个顶层 DP 都在 `enco-kernel` 里。这不算耦合，是可读性问题。按工程专题的拆分条件（明确的边界、独立的依赖成本、稳定的变化原因），等建议 3 去掉锁之后，三者之间只剩单向依赖：执行读 `View`、上报 `Verdict`，演进经 Store 与 Event 回到 Session。到时拆开的代价很低。

## host

| FR | DP（模块） |
|---|---|
| H1 记忆：权威与派生索引 | `memory/`，独立的库与版本 |
| H2 持久化事实，提交时检查前置条件 | `store/`，`SqliteStore` |
| H3 把 home 变成登记 | `development/` |
| H4 报告状态与下一步 | `status/` 与 `development/render/` |
| H5 渠道的收发与投递结算 | `channel/` |
| H6 原生能力与救生集 | `tools/` |
| H7 供给常驻说明 | `context.rs` |

|  | 记忆 | store | development | status | channel | tools | context |
|---|---|---|---|---|---|---|---|
| H1 记忆 | X | 0 | 0 | 0 | 0 | 0 | 0 |
| H2 持久化 | 0 | X | **x** | 0 | **x** | 0 | 0 |
| H3 登记 | 0 | X | X | **x** | 0 | 0 | 0 |
| H4 报告 | 0 | 0 | X | X | 0 | 0 | 0 |
| H5 渠道 | x | X | 0 | x | X | 0 | 0 |
| H6 原生能力 | 0 | 0 | X | 0 | 0 | X | 0 |
| H7 常驻说明 | 0 | 0 | x | 0 | 0 | 0 | X |

记忆有自己的库与版本，独立于 store，是下面第 1 条所要的形状的现成例子。三个上三角元与三处放错归属者的事实：

1. **派生缓存挂在权威的格式下（H2 ← development）。** `builds` 与 `manuals` 两张表定义在 `store/schema.sql:239,249`，受 `SCHEMA_VERSION` 与迁移约束。`Development` 持有具体的 `Arc<SqliteStore>`（`development.rs:70`），并在 `development/cache.rs:24` 给它加 SQL 方法，绕开了 Store 端口。构建缓存与手册是可以丢弃的派生物，多节点专题也把构建缓存列为节点上可以随时重建的东西，它们不该随权威一起迁移。
2. **迁移读取渠道的私有类型（H2 ← channel）。** `store/migration/documents.rs:244` 按 `crate::channel::State` 解码连接状态，`State::origins_mut`（`channel.rs:75`）只为这次迁移而存在。全库一个版本号是 60/95 的取舍，应当保留；改写规则却应当由连接的归属者交出，store 只负责编排。
3. **`development` 与 `status` 互相依赖（H3 ← status）。** 两个模块互相 import（见演进矩阵的注 ³）。同一组 Attention 还被措辞两次：一次在 `development/render/situations.rs`，一次在 `channel/connection/status.rs:62`；后者在 `:76` 用 `_ =>` 兜底，新增情况时编译器不会提醒。
4. **隐私规则按工具名编码（H5 ← 记忆）。** `channel/settings.rs:74,107` 用 `memory_tool_specs()` 判断群的 profile 会不会泄露主人的私事。"这个工具会读到主人的私事"是工具自己的事实，应当像 `effect` 一样由工具声明。现在 `fs_read` 与 `shell_exec` 能否进群，只取决于主人有没有写对白名单。
5. **组合根的环（跨 kernel 与 host）。** 注册表做准入需要宿主的工具名，记忆工具与开发工具又依赖注册表，所以名字与处理器分两处声明（`apps/enco/src/compose_root.rs` 的 `host_tool_names`），到运行时才在 `snapshot.rs:83` 比对。这是在下游补一项本可以在源头固定的约束。
6. **小处。** `"main"` 写死在 `channel/connection/input.rs:220` 与 `conversation.rs:101`，没有共用的常量；`development/build.rs:143` 用 `Utc::now()`，没有用注入的 Clock；`context.rs:5` 为了错误类型依赖 `development`。

## 插件与 WIT

| world | 导出 | 导入 | FR |
|---|---|---|---|
| `completion-plugin`、`embedding-plugin`、`provider-plugin` | lifecycle + completion、embedding 或两者 | 无 | P1 翻译模型协议 |
| `decision-plugin` | lifecycle + decision | 无 | P1 翻译判断服务 |
| `channel-plugin` | lifecycle + channel | 无 | P2 解释聊天协议 |
| `composer-plugin` | lifecycle + composer | 无 | P3 组装请求 |
| `tool-plugin` | lifecycle + tools | host | P4 作用于外部 |

|  | lifecycle | completion 等 | channel | composer | tools + host |
|---|---|---|---|---|---|
| P0 自我描述与自检 | X | 0 | 0 | 0 | 0 |
| P1 翻译模型协议 | X | X | 0 | 0 | 0 |
| P2 解释聊天协议 | X | 0 | X | 0 | 0 |
| P3 组装请求 | X | 0 | 0 | X | 0 |
| P4 作用于外部 | X | 0 | 0 | 0 | X |

lifecycle 先定：`describe` 是唯一接受或拒绝配置的地方，各导出接口只对已被接受的配置做投影。其余部分是对角阵，而且由结构保证：加载时 `enco-wasm/src/runtime.rs:114` 拒绝导入 host 的非工具组件；`cargo xtask boundaries` 让插件与 SDK 引用不了宿主的 crate。

宿主一侧，翻译（零导入的映射器）、传输与凭证（`credentials.rs`、`origins.rs`）、原文先于解读（`Provider::complete` 的 `record` 与 `evidence` 表）三者分开，映射器的新代际因此可以在历史原文上重放。

缺口：

- **工具仍然自己翻译外部内容。** web 这类工具既做 I/O，又解析网页，"外部进入 ⟺ 已映射且已钉住"对工具还不成立。路线图「之后」的"已有的外部翻译收敛到映射器"已经列出这一项。
- **概念表与代码不一致。** 总纲的概念表写 Capability 为 Tool、Provider、Channel、Context、Observer、Mapper，ID 为 `(节点, 插件名, 名称)`。代码中的能力种类是 tools、completion、embedding、decision、composer、channel；`CapabilityId` 只有 `(node, name)`（`enco-core/src/capability.rs:6`），而且只用于工具。Observer，以及"预处理入站""放行工具调用"两个策略点，在代码中都不存在。
- **可移植性风险。** wasmtime 只开了 `cranelift`（根 `Cargo.toml:45`）。据我所知，iOS 不允许 App Store 中的应用生成可执行代码，P5 的手机完整节点大概要改用 wasmtime 的 Pulley 解释器，composer 在解释器下会明显变慢。我没有验证这一点。

## 信息公理

- **降低信息量的设计**：十个概念；同一种语义只有一条路径；fail fast；常驻工具只有救生集；请求只解析记录。它们都在提高 Agent 一次做对的概率。
- **有意留下的高信息量**：语义上的退化不触发自动回退，健康只统计能归因于代际本身的失败（代际专题「健康只统计能归因于代际本身的失败」），由 Agent、fixture 与评测发现。这是"自动机制只做有证据的事"的取舍，不建议改；"评测作为健康信号"在路线图「之后」。
- **Space 新增的概念**：`nodes`、草稿、单元基准、冲突、亲和，都会成为 Agent 的认知负担。一条总规则比六条各自的规则信息量小，这是建议 1 的另一层理由。

## 建议

按重要性排列。

### 1. 用一条总规则统一 Space 中节点的输入

**情景**：前五个非对角元来自同一个根因（「演进与延续」一节）。

**建议**：把那条总规则写成 M45 的一条判断，问题 4、5、6、14、16、17 都作为它的推论；问题 14 据此并入意图。

**代价**：改了 `AGENTS.md` 或角色说明要登记才生效；守护进程不再从环境变量读取配置，问题 16、17 的工作要进入 M45 或紧随其后。

### 2. 配置代际在跟随的节点上验证

**情景**：配置代际"登记即健康"，因为登记者用真实调用验证过接线；在 Space 中，这只对登记者的环境成立。问题 5 的第 6 条写了带 `nodes` 的条目在节点上打开、试用与回退，没有写不带 `nodes` 的 endpoint。

**建议**：一个节点跟随配置登记时，对新出现的使用发同样的真实调用；失败就在本节点机械地留在上一份配置，并经"查看同伴的跟随结果"报告。这是代际专题「有意的命令守住接线，机械恢复只求回到能运行的状态」在跟随上的直接应用。

**代价**：跟随需要联网；各节点可能暂时运行不同的配置，而运行本来就按节点记录。

### 3. 去掉注册表的锁对 Session 接纳的串行化

**情景**：见 kernel 一节的「执行与演进的双向耦合」。

**建议**：只保留 Round 开始时解析失败这一条保证。登记仍然检查它看得到的 Session，但不再与接纳串行化，注册表也不再读 Session 的谱系。之后考虑在 M45 把注册表移出 `enco-kernel`。

**代价**：单机上，命名了一个正在被删除的 profile 的新 Session，要到第一个 Round 才失败，与跨节点时相同。

### 4. 定下能力位置的路由规则，让自我修改服从它

**情景**：模型看到的工具名不含节点，而 `fs_*`、`shell_exec` 与 `self_*` 在每个节点上都有同名实现。草稿在节点的 home 里，Agent 漫游走了，草稿留在原地。多节点专题已经判断界面位置、执行位置与能力位置三者独立，但还没有规定同名能力去哪个节点。

**建议**：按 Session 工作目录所在的节点路由，自我修改也服从这条规则：草稿在哪个节点，工具就去哪个节点；Agent 漫游之后经 invoke 回到那里继续。长期看，工作区就是一棵有自己单元基准的意图树，home 只是主人的那一棵；多个 Agent 并行修改就是多个工作区，委派今天已有"需要并行写入时由父 Session 各给一个目录"的规则。问题 4 的协议不变，只是基准的键从节点换成工作区。

**代价**：跨节点的 fs 与 shell 都要经 invoke，M47 本来就要做；工作区作为一般概念是新的形态。M45 只需让问题 4 的基准以后可以换键。

### 5. 离线时的自我修改（待研究）

**情景**：CP 让少数派一侧不能登记，离线节点上的 Agent 只能机械恢复，不能登记修复。两个维度真正对立的地方只有这一处。

**可能的方向**：只作用于本节点的意图，由本节点单写，不经共识，依据是多节点专题「可变事实放在检查它的不变式所在之处」。难点在于跨作用域的准入，例如全局配置引用了只属于某个节点的插件。值不值得，我不确定。

### 6. host 的修正

- 构建记录与手册的导航单独存放，像记忆索引一样，版本变了就丢；`Development` 只经端口或自己的缓存访问它们。
- 连接状态的迁移规则由渠道交出，store 只负责编排。
- `status` 独占 Attention、Step 与它们唯一的措辞；`development` 与 `channel` 只依赖它，去掉 `_ =>` 兜底。
- 工具声明自己是否会读到主人的私事；群 profile 的检查只读这份声明。
- 用一个穷尽的原生工具枚举同时产出名字与处理器，让两者的不一致无法表示。
- `"main"` 收进 core 的常量；构建记录的时间用注入的 Clock。

### 7. 概念表照代码改写，P5 之前验证 Pulley

概念表按"契约只包含已有使用者验证过的东西"照代码改写：Mapper 是非工具能力共有的性质，不是一种能力；Observer 与另两个策略点留在路线图，有使用者时再写回总纲。P5 开始之前，在 iOS 上用 Pulley 测一次 composer 与映射器的开销。

## 待对齐

1. 建议 1 的总规则是否作为 M45 的判断，问题 14 是否据此并入意图。
2. 建议 2：配置跟随时是否在本节点验证与回退。
3. 建议 3：是否去掉串行化；之后注册表是否在 M45 移出 `enco-kernel`。
4. 建议 4：路由规则在 M45 还是 M46 定；问题 4 的基准是否预留按工作区的键。
5. 建议 5 是否值得研究。

## 对齐之后要改写的设计文档

只列出处，按"一处"的规则改写：

- 总纲：概念表（建议 7）；不变式「运行中的行为 ⟺ 已登记的代际」中常驻说明的例外（建议 1）。
- 多节点专题：节点输入只有期望状态与写明的节点环境（建议 1）；能力位置的路由规则（建议 4）。
- 代际专题：「配置在登记时验证，所以登记即为健康」在跟随节点上的适用范围（建议 2）。
- Session 专题：「Session 只记 profile 的名字」中在用的 profile 不能删除的保证强度（建议 3）。
- 插件专题：工具声明是否触及主人的私事（建议 6）。

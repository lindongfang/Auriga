# Design

## Context

起点 757d6903。公共协议已迁至 auriga-protocol。两次更名共享宿主装配、锁文件与依赖门禁，按顺序提交，分别重跑护栏，最终在同一干净快照验收。

## Goals / Non-Goals

调整包标识与消费路径，保持当前七包运行行为。不改存储格式、授权、协议版本或驱动运行位置。工作空间、控制库和运行库提取各自另行验收。

## Decisions

1. 先将 crates/transcript 改为 crates/transcript-store，auriga_transcript 改为 auriga_transcript_store。维持 protocol、platform 两条工作区边。保留 transcript.db、blobs/、版本 6、写线程名和错误语义。用基准版本在临时目录生成合成历史与附件，再由新包读取。禁止打开用户数据库。
2. 再将 crates/harness-driver 改为 crates/harness-protocol，auriga_harness_driver 改为 auriga_harness_protocol。检查静态扫描根路径及实收数据。ACP 初始化 info.name 的 auriga-harness-driver 是已有对端可见身份，保留字面值及测试断言。不能改用新包名或依赖 Cargo 包名推导。维持仅依赖 platform 的工作区闭包。
3. 两步各自修正当前命令、依赖检查、分段路径与实际链接。长期套件和对应最新归档用例定义必须逐项一致，执行结果及历史叙述保留。Rust 导入重排交给 rustfmt。新旧清单除更名与排序外相同。
4. 若首步发现历史或附件不可读，停止第二步。第二步不得更改客户端真源、TypeScript、线上帧或数据库。无新控制面写方和启动参数。

5. RTH-R1-001：截断标记已写入正文，旧包名是持久数据的一部分。保留原文供增量追加识别。以独立旧标记构造 4096 字节条目并跨重开追加一字节，原丢弃量 73 必须变为 74，头部不动。禁止重新截断旧标记或重写已有历史。

## Risks / Trade-offs

全局替换会污染握手值、运行标识和既有目标包名。依赖树与护栏测试不能证明线缆一致，须另验受管子进程输入、异常隔离和旧数据读取。旧构建缓存会嵌入其他工作树路径，使用独立构建目录。

## 出站启动参数与线缆 JSON 对照表

| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
| --- | --- | --- |
| ACP 初始化 | 原始入口参数，info.name 保持 auriga-harness-driver | 不注入模型、权限或环境 |
| Codex 启动与常规回合 | 原有 app-server 最小参数，turn/start 未改字段 null 或省略 | 观测态不生成 override，仅显式设置才传 effort |
| resume / load | 复用原生标识，恢复后未改项省略或 null | 不回填观测到的模型或配置，不影响同进程其他会话 |

## Migration Plan

两步各自完成定向测试后提交。集成快照复验两包与宿主。失败按后进先出回退对应源码提交，不降级数据库，不重发原生请求。

## Open Questions

本次纯更名无待决产品语义。

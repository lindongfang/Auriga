# Tests

## 共用执行条件与真实边界

Windows、macOS、Linux 各用独立临时数据根、构建目录、随机回环端口及真实本地 Git 仓库。仓库含初始提交、两个分支及中文空格路径。仅故障注入使用可控 Git 替身，宿主集成用仓内模拟驱动及真实进程、控制面、存储和文件系统。正常结束、失败或取消均先回收本次进程树，再清理本次临时资源。核对实际执行数，缺平台或环境记 `not-run`。日志仅存 `testing/runs/extract-workspace-operations/`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | WSPACE-001、WSPACE-002、WSPACE-003、WSPACE-004、WSPACE-008 |
| proposal.md | Success Criteria | SC2 | WSPACE-005、WSPACE-006、WSPACE-007、WSPACE-008 |
| proposal.md | Success Criteria | SC3 | WSPACE-003、WSPACE-004、WSPACE-006、WSPACE-007、WSPACE-008、WSPACE-009 |

## Cases

### WSPACE-001 仓库探测迁移对照

- 用例级别：L5
- 操作步骤：先在旧 platform 实现对仓库根、子目录、关联工作树、普通目录和不存在的路径调用探测及分支查询，记录相对临时根的结果和错误分类。切换到 workspace 后在迁移创建与删除前对同组输入重放，核对宿主端口映射。
- 预期结果：仓库及子目录指向同一规范主根，关联工作树保留自己的当前分支并识别主根，分支列表一致。非仓库返回空，缺失路径报 InvalidPath，端口结果与基线相同。

### WSPACE-002 工作树创建、冲突与受管删除

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-workspace --locked` 的工作树回归。创建后分别试重名分支、占用目录、无效基准和非法分支。对主仓库、受管根、一级目录、外部兄弟、穿越及外链尝试删除。对合法两级目标分别模拟短暂占锁、持续占锁和永久错误，释放后清理并检查 Git 元数据。
- 预期结果：新树可独立编辑，非法分支零启动，其余失败分类与基线一致且原文件完好。拒绝全部越界目标。短锁确有重试后成功，持续锁耗尽预算后报错，永久错误不重试。正常删除以主仓库为工作目录，目录和工作树登记消失，本地分支保留。

### WSPACE-003 Git 取消、超时与管道排空

- 用例级别：L5
- 操作步骤：为工作树和文件 Git 调用设置独立测试超时保护，记录替身参数、环境及根进程和后代 PID。分别构造输出超限、阻塞至命令超时、根进程先退而后代持管道超过排空宽限。文件入口在阻塞期间及调用结束后用传入登记表的 `is_pid_managed` 查询根进程。两入口均用平台存活检查核对根进程和后代，并检查读线程回收与调用耗时。
- 预期结果：参数独立传递，不经 Shell，工作树路径参数受 `--` 保护，变更统计设置 `GIT_OPTIONAL_LOCKS=0`。文件 Git 根进程运行时可查到受管状态，结束后查询为假。输出有界，命令超时或管道排空宽限耗尽时执行器回收进程组，管道读线程退出并在测试保护超时前返回，根进程及后代均已退出。错误不泄露绝对路径或原始标准错误。阶段 2 未新增外部取消能力，登记表仅用于启动与查询。

### WSPACE-004 宿主创建失败补偿和共享保护

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-control-plane --locked worktree_create_fork_rollback_sibling_guard_and_cleaning_mutex_hold` 与 `cargo test -p auriga-node --test git_worktree_isolation --locked`。对照创建或派生失败、成功后重启、兄弟共享、默认保留和显式清理，记录进程退出及删除顺序。
- 预期结果：失败仅补偿本次新增受管树。重启后绑定可恢复，默认保留且共享期间禁止清理。最后引用解除并获清理许可后先排空受管进程再删除，清理期间不得并发复用。

### WSPACE-005 变更列表与实际帧预算

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-node --test workspace_fs_sandbox --locked` 的 DAEM-031 及文件解析单测。构造新增、修改、删除、重命名、重型目录、无 HEAD 与非 Git 目录，切换 changedOnly 和同名前缀路径段。保留少量变更并增加普通文件至超过预算，编码完整响应。
- 预期结果：状态、增删行数、路径段过滤及排序与基线相同，跳过重型目录。非 Git 仅变更模式为空。超预算优先保留变更，标明截断，实际控制帧小于 256 KiB。

### WSPACE-006 受限读取、授权与临时引用

- 用例级别：L6
- 操作步骤：运行 workspace_fs_sandbox 的 DAEM-030、032 和控制面 `b07_control_plane_delegates_trusted_workspace_path_guards_and_auth`。用四角色访问，覆盖缺失会话、绝对路径、穿越、.git、外链祖先下缺失叶、悬空链接及 Windows 目录联接。读取含 NUL、非法 UTF-8、128 KiB、512 KiB 及各上界加一字节的普通文本或二进制样本，另取已删文件和双份 220 KiB 基线及正文。检查下行、认领、释放、断连与过期清理。
- 预期结果：仅获授权的 LocalOwner、RemoteClient 可访问可信会话根，LocalAdmin 和 RemoteNotifier 被拒，缺失会话报 InvalidRequest。越界无内容，二进制或超限分别标记且无正文。普通小文本至 128 KiB 内联，更大至 512 KiB 由宿主生成只读 ws-* 引用，双份可逐字节取回，删除项保留 HEAD 基线。控制帧小于 256 KiB，引用不可认领或释放，断连保留、到期不可读。日志和公开错误无敏感路径与正文。

### WSPACE-007 浏览与单级目录创建

- 用例级别：L5
- 操作步骤：运行 workspace_fs_sandbox 的 host_list_directories、host_create_directory 和控制面同名授权测试。在隔离家目录下准备普通文件、多级目录和两种 .git 标记，浏览默认位置及家目录简写，使用有无写权限的身份分别创建合法目录、重名目录和含分隔符或穿越段的名称。
- 预期结果：仅列直接子目录且正确标识仓库，不读文件正文、不启动 Git。创建只在获准父目录下新增一级，未授权、重名、非法名称错误可区分且无额外写入。

### WSPACE-008 工作区外最小消费者

- 用例级别：L6
- 操作步骤：在仓库外建立独立 Cargo 项目，仅以路径直接依赖 auriga-workspace，使用独立目标目录执行 `cargo run`。从公开接口传入临时根、Git 查找与进程登记输入，探测仓库、建立受管树、创建和浏览子目录、写入测试夹具、枚举变更、读取文本、尝试越界读取，最后移除工作树。用 `cargo tree -e normal` 核对闭包。
- 预期结果：无需工作区特性合并、宿主启动或控制面类型即可编译并实际完成操作，路径、变更和读取结果与前述用例一致，越界失败。正常依赖闭包无宿主、控制面、客户端协议或 SQLite。

### WSPACE-009 八包依赖及平台隔离

- 用例级别：L1
- 操作步骤：运行 `cargo metadata --locked --format-version 1`、`cargo test -p auriga-node --test workspace_dependency_rules --locked` 与 `cargo tree -p auriga-node --edges normal --no-default-features`。对照迁移前图、公开签名、系统调用位置和 CI 扫描路径，确认规则覆盖新目录。
- 预期结果：八个成员，仅新增 host → workspace → platform 两条内部边，无新增第三方依赖，普通节点无图形依赖。系统接口、受管启动和进程存活检查归 platform，Git 语义仅在 workspace 实现，宿主保留协议转换与临时引用，控制面端口和授权裁决不变。

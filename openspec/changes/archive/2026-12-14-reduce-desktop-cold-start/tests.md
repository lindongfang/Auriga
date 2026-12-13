# Tests

## 共用执行条件与真实边界

从仓库根目录对同一干净受测提交执行。先运行 `npm --prefix clients run build:candidate`，PV2 的 Cargo 进程使用 `TAURI_CONFIG={"build":{"frontendDist":"../../clients/apps/desktop-workbench/dist/vue-candidate"}}`。每组独享临时数据、日志、端口与测试进程，Windows 使用隔离的 WebView2 用户目录。成功、失败或取消均核对本组宿主停机和进程回收，只清理本次临时资源。脱敏记录放入 `testing/runs/reduce-desktop-cold-start/`，缺环境或零用例记 `not-run`。

PV3 使用真实桌面、系统 WebView 和独立宿主，冒烟模式跳过已保存远端的自动连接。PV2 使用真实本机通道和回环测试节点，DESK-002 的会话进程为受管模拟驱动，启动单测用可控任务复现时序与故障。均不代表真实模型会话验收。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | DCS-001 |
| proposal.md | Success Criteria | SC2 | DCS-002、DCS-003、DCS-004 |

## Cases

### DCS-001 Windows Vue Release 冷启动和热附着预算

- 用例级别：L6
- 操作步骤：无并行构建或测试时运行 `node testing/suites/desktop-workbench/vue-startup.mjs --release`。核对五个全新目录各一次冷启动，再用另一个目录预热一次，同宿主热附着五次。保留全部样本，分别升序取第三值，与基线 `a9dea76a` 对照。三平台 CI 无参数调试版冒烟另记。
- 预期结果：各轮正常退出，每组宿主停止成功。握手时间非负且不晚于首次请求 `desktop_bootstrap_state`。冷启动到该请求的 `coldReady` 与含进程退出的 `coldTotal` 中位数各 ≤1500 ms，热附着握手 `hotAttach` 中位数 ≤300 ms。预热不计入，保留原计时点，不据此推断历史渲染完成。

### DCS-002 并行准备的完成顺序、失败和同步回退

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --features desktop-shell --locked --lib -- startup --test-threads=1`。控制身份与附着分别先返回，覆盖附着失败时身份尚未结束、身份加载报错及同步回退分支。核对完成顺序、调用次数、返回值与资源释放。同步路径直接调用或注入创建失败，不耗尽系统线程。
- 预期结果：握手计时在收到 Welcome 时结束。附着成功且身份初始化已有结果后才交付远程池。附着失败仍回收准备任务，禁止启动远程连接，已生成的独立身份可复用。身份失败保留脱敏错误和本机功能，不能借用宿主身份授权。同步回退只执行一次准备，遵循相同成功与失败规则。

### DCS-003 锁争用、断连与退出清理

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --features desktop-shell --locked --test m3_desktop_shell -- desk_002 --test-threads=1`。检查关闭客户端、再次附着、守护退出和占锁无通道的结果。结合启动单测和附着循环核对拉起次数、重试间隔和最后一次等待上界。
- 预期结果：已有可用通道直接附着。通道不可达且锁空闲时单次启动最多拉起一次宿主，锁被占时不再拉起、不删锁。指数退避不越过原截止时间安排等待，到期明确报错。关闭客户端不终止后台活跃任务，再附着保持同一代际，守护退出能通知断连并回收受管进程。

### DCS-004 本机直启、设备身份与多节点授权

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-host --features desktop-shell --locked --test m4_desktop_multinode_and_remote_mode -- desk_010 desk_011_multinode --test-threads=1`，核对两项均执行。检查空目录直启、旧配置重读、本机握手、桌面设备身份和双节点配对，复核指纹不匹配、自连与撤销后的状态及日志。
- 预期结果：本机经首帧 Hello 握手获得 LocalOwner。旧配置保留远程节点，废弃模式参数仍被拒绝。桌面设备身份与宿主节点身份分离。有效配对可用，指纹不符、自连或撤销均拒绝且不自动重试，配置和日志无私钥或配对令牌。

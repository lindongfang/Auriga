# Design

## Context

[ADR-0046](../../../docs/architecture/decisions.md#adr-0046-节点独立交付与桌面合并安装)与[交付计划](../../../docs/plans/backend-refactor/overview.md#构建与打包)确定节点可独立部署，Windows 桌面用一个安装包同目录交付两个进程。[普通桌面构建](../../../clients/apps/desktop/src-tauri/tauri.conf.json)未启用打包。现有[外部客户端检查](../../../testing/ci/client-consumers.mjs)验证编译和接口反例，尚需同版工作区外程序真实接入。构建、成包、安装和运行分别取证。

## Goals / Non-Goals

- 按[提案](proposal.md)和[桌面增量](specs/desktop-shell/spec.md)形成可复做的 Windows 组合包和回退验证。独立节点、客户端与普通桌面分别核对生产特性和运行时可达性。
- 不改变 12 包划分、节点身份、应用标识、数据根、信任裁决、协议版本、默认远程状态或进程所有权。不发布、不用真实签名身份、不接入真实厂商、不在用户当前机器试装。无桌面整体迁移、自动更新服务和动态第三方代码。

## Decisions

### 三个独立构建入口

每次从干净提交开始，将提交、目标平台、工具版本、锁文件、特性与输入输出摘要关联。无头入口先在无前端产物和图形依赖的环境构建 `auri`。正式构建按受测提交导出本地只含受跟踪输入的源码副本，核实路径、Git 对象及无既有前端构建输出。副本不含工作树元数据，不登记为 Git 工作树。先构建无头程序，再准备前端。记录实际链接依赖。当前机器安装了图形开发工具时，无图形系统实跑条件另列。客户端在工作区外分别关闭默认特性，仅启用 `local` 和仅启用 `remote` 各构建同版可运行例程。分别执行既有的编译检查与同版进程实连。普通本机连接先走本机管理权限。会话操作使用获准的独立配对测试客户端，不赋予任意外部二进制桌面身份。旧客户端、管理员、提醒角色、未配对连接按既有能力区分拒绝和允许项。既有桌面握手和受控节点观察者单列。

[高风险管理命令](../../../docs/architecture/security.md)的成功路径需要真人在真实终端核对指纹并确认。普通发行程序只能按[命令行入口](../../../crates/node/src/cli.rs)开启隔离回环监听和审批设备。缺少操作人员时仍构建工作区外的两份例程，复核普通本机连接、非交互拒绝，另以测试宿主的已授权回环通道核实外部程序的远程实收。不得代输确认、预写信任账本或改变生产授信。后者不证明普通发行程序的真人配对和授权后续链路通过。

普通桌面另建空输出目录，按锁文件构建工作台和普通 `auri-desktop`。检查生产依赖闭包、实际构建特性、窗口权限、内容安全策略和嵌入资源。禁止用工作区全特性测试产物覆盖打包输入。以同一提交分别构建的两份普通发布程序和构建清单作为唯一组包来源。构建入口自己产生并核对来源与哈希，拒绝混合版本、不同目标、测试或嵌入构建、缺失文件及改动后的输入。分别记录程序产品版本和安装器版本，不把安装器版本当作握手主版本。

系统已有开发运行库可能掩盖缺件。Windows x64 的独立交付与组包候选均用同一 MSVC 目标。节点显式指定目标，限独立交付候选的构建进程按 [Rust 的 C 运行库链接选项](https://doc.rust-lang.org/reference/linkage.html#static-and-dynamic-c-runtimes)设置 `-C target-feature=+crt-static`。普通桌面保留[已有构建入口](../../../clients/apps/desktop/src-tauri/build.rs)及锁定的 `tauri-build` 对 `static_vcruntime` 的调用，按实测链接结果核对，不叠加另一套链接覆盖。安装器的嵌入检查用 [MSVC 静态运行库选项](https://learn.microsoft.com/en-us/cpp/build/reference/md-mt-ld-use-run-time-library?view=msvc-170)。无额外运行库下载、提权或任意 DLL 复制。核验两份候选和嵌入检查的实际导入表，拒绝仍依赖未交付的开发运行库或调试库。普通默认构建用于对照，不能据此判定交付版本。按[微软部署说明](https://learn.microsoft.com/en-us/cpp/windows/determining-which-dlls-to-redistribute?view=msvc-170)记录工具版本和静态链接取舍，运行库安全修正需更新工具并重新构建、验证候选。保留系统 WebView2 要求和无开发环境的实际运行检查。

节点程序目前没有 Windows 文件版本资源。仅对本次从受审源码构建、未被替换的节点程序执行 `auri --version`，核对[产品版本](../../../crates/protocol/src/lib.rs)和构建记录。桌面程序核对其文件版本资源与普通构建的工作区版本。校验包时从本次构建记录和字节对照验证身份，不执行包内或负例中来源待核的程序。安装器使用独立的三段版本，隔离维护测试可为同一受测程序构建两个可区分的安装器版本，不能以此证明跨产品版本协议兼容。

### Windows 长数据目录

保留用户给定的数据根、端点标识、选主锁与授权，不改工作区和厂商进程看到的路径。仅在两库访问本机数据库文件时处理 Windows 长路径。锁定依赖内的 SQLite 需要同时处理系统文件路径和虚拟文件系统允许的路径长度。普通路径可能在主文件创建前失败，也可能直到建立写前日志时才失败。使用已存在父目录的无损绝对路径与原文件名，按需保留或生成系统扩展形式，配合自带的 `win32-longpath`。不把短路径成功外推到长路径，不用字符串截短、映射盘符、切换数据根或复制数据库。保留非 Windows 常规路径、特殊内存库语义及原有打开标志。遇到无效路径仍按原语义拒绝。

控制库和展示库分别负责自己的打开入口，控制库不依赖平台包，不添加跨库共享连接或 Node 直连数据库。写入、只读诊断、重开、版本保护、备份恢复和展示查询逐项核对。同一目录的常规及扩展拼法必须指向同一实体，不跳过锁，不能因重开另写一份。用隔离的短目录、写日志失败长度、282 字符目录及多字节目录比较两库能否读写、重开并释放锁。在原 DAEM-005 整个崩溃恢复流程复验，保留原 10 秒门槛。在重启前以只读方式验证脏表、两个会话的代际和实际水位，重启后分别检查脏会话重置与已完成会话原代续接。前后均核对本机授权状态查询，不用仅连接成功或展示库降级作成功依据。控制库失败不可提前就绪。

### Windows 单包装配

使用本机 Windows Installer 数据库接口和 CAB 工具制作按当前用户安装的 Windows x64 MSI。默认路径为当前用户的程序目录，版本目录内同时放置 `auri.exe`、`auri-desktop.exe`。按[安装范围](https://learn.microsoft.com/en-us/windows/win32/msi/installation-context)固定为当前用户，执行序列也须拒绝改用计算机范围。用户数据、身份、配置、会话、配对和工作区不作为组件或清理目标。普通桌面资源随其程序，系统 WebView2 运行时为明确前提。保留独立构建运行方式，避免在包内再带一套后台节点。安装不自动启动程序、联网下载或注册系统服务。

在独立输出目录调用工具，设置固定产品族标识、各版本的产品标识和包标识，按目标目录和组件规则分配组件标识。显式校验 x64 摘要、64 位组件、安装范围、文件记录、嵌入 CAB、安装操作与升级表。按[用户配置文件组件检查](https://learn.microsoft.com/en-us/windows/win32/msi/ice38)和[目录清理检查](https://learn.microsoft.com/en-us/windows/win32/msi/ice64)核对组件的当前用户注册表键路径与仅在空目录时移除的安装目录。不同版本应能区分注册、安装位置和实际文件。两份程序分别做输入到解包的字节比对，核对安装时实际登记、快捷入口和运行路径。记录两次组包的工具、命令、版本、清单和校验值。时间戳和包标识单列，不能把两次都成功生成文件作为内容校验。

构建前锁定 Git 提交、锁文件与前端产物，核对普通 Cargo 构建的可执行输出、功能开关与摘要。开发树改动须记录逐文件对象。交付核验另在干净受测提交上执行，不能从文件名或时间推断版本。[升级表](https://learn.microsoft.com/en-us/windows/win32/msi/upgrade-table)按三段产品版本识别较旧版本和阻断降级，不借第四段区分补丁。旧版和新版均按[当前用户范围](https://learn.microsoft.com/en-us/windows/win32/msi/major-upgrades)安装。

按[当前用户应用目录](https://learn.microsoft.com/en-us/windows/win32/msi/localappdatafolder)使用其下的 `Programs\Auriga\<版本>`，安装上下文遵守 [ALLUSERS 规则](https://learn.microsoft.com/en-us/windows/win32/msi/allusers)。目标限定本产品及相应版本目录，工作台快捷方式指向该目录里的普通桌面程序。受测包不接受外部指定替代载荷位置，不信任调用者传入的已装路径。维护时同时核对本用户产品登记、目录解析和实际文件，禁止把任意同名进程、开发副本或空白值当作本产品的运行依据。

[摘要的字数属性](https://learn.microsoft.com/en-us/windows/win32/msi/word-count-summary)标明使用压缩源且无需提升权限。每个版本独立登记当前用户组件键与指向对应普通桌面文件的[开始菜单快捷方式](https://learn.microsoft.com/en-us/windows/win32/msi/shortcut-table)。[卸载旧组件时会清理关联快捷方式](https://learn.microsoft.com/en-us/windows/win32/msi/removeshortcuts-action)。因此旧版和新版不能共用同一个快捷方式文件名。升级后验证只保留新版入口并实际启动，事务回滚时验证旧版入口仍可启动，不能只看程序文件存在。

维护检查使用随包嵌入的 [Windows Installer DLL 操作](https://learn.microsoft.com/en-us/windows/win32/msi/custom-action-type-1)，限打包工具目录内的独立源码和系统 SDK。只核对安装条件、路径、文件、占用和事务状态。按[安装操作权限](https://learn.microsoft.com/en-us/windows/win32/msi/custom-action-security)保留调用用户身份，不安装常驻组件或注册后台服务，不向操作传递凭据、命令行或用户目录中的业务数据。普通包与故障样本的差异必须能逐项核对。仅在隔离机测试包内通过[显式失败操作](https://learn.microsoft.com/en-us/windows/win32/msi/custom-action-type-19)中断已开始但未提交的事务，先核实故障入口实际命中。

### 有占用的维护及回滚

两版使用隔离目录保持每一版两个程序相邻。维护前核实本产品的真实安装位置、两个程序的运行和文件占用情况。检测不全、占用或无权判断时明确失败，保留原组合。覆盖交互式和静默执行、修复、升级和卸载，不能只在界面层执行检查。所有工程检查仅生成和读包，用户设备不运行安装事务。

关闭安装器自动结束应用的行为，保留文件使用检查。[关闭自动终止](https://learn.microsoft.com/en-us/windows/win32/msi/msirestartmanagercontrol)的 `MSIRESTARTMANAGERCONTROL=DisableShutdown` 不能单独证明不会延迟替换文件。要求维护前和切换时均能拒绝占用、处理并发启动，禁止主动结束进程、代发停止或排队在系统重启后破坏旧组合。任何状态未获实证时暂停安装门禁。

[InstallValidate](https://learn.microsoft.com/en-us/windows/win32/msi/installvalidate-action) 的占用提示可能被跳过。维护检查随包构建并在执行序列同步运行，不依赖交互界面或调用者指定待检文件。依据本产品登记和已解析目标核对路径，不处理无关应用和用户数据。在事务前、文件操作前后核实占用及两份程序的预期状态。按 [RollbackDisabled](https://learn.microsoft.com/en-us/windows/win32/msi/rollbackdisabled) 拒绝禁用回滚的事务。结合[在用文件标志](https://learn.microsoft.com/en-us/windows/win32/msi/replacedinusefiles)与重启状态检查，发现延迟替换须在提交前失败。禁止用压制重启提示代替检查。执行序列中的即时检查放在 [InstallExecute](https://learn.microsoft.com/en-us/windows/win32/msi/installexecute-action) 之后和提交之前。按 [延迟操作上下文](https://learn.microsoft.com/en-us/windows/win32/msi/obtaining-context-information-for-deferred-execution-custom-actions)的限制，只在即时操作中读取重启模式和安装属性。延迟操作只使用由安装会话核实的本产品路径和版本，不把查询不到的模式当作未请求重启。隔离机另核对并发占用、磁盘摘要、安装结果和重启后状态，不能仅以静态序列推断实际排程与回滚结果。

维护检查用[产品族枚举](https://learn.microsoft.com/en-us/windows/win32/api/msi/nf-msi-msienumrelatedproductsw)和[当前用户产品登记](https://learn.microsoft.com/en-us/windows/win32/api/msi/nf-msi-msigetproductinfoexw)对照[已解析目标目录](https://learn.microsoft.com/en-us/windows/win32/api/msiquery/nf-msiquery-msigettargetpathw)。[组件键路径](https://learn.microsoft.com/en-us/windows/win32/api/msi/nf-msi-msigetcomponentpathexw)在此方案中是注册表项，不能当作程序路径。仅对核实过的两个具体程序路径使用[文件使用情况登记](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmregisterresources)和[占用查询](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist)，结合文件访问检查。仅判断有无占用和是否需要重启，不输出进程清单，不请求结束或重启程序，每次查询后[结束检查会话](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmendsession)。另以对两个文件之一保持占用、同名异目录及状态不明的独立对照确认，静态结果不能保证切换期间无竞争。

将新版完整落盘、登记切换与移除旧版置于可回滚事务，依[安装事务顺序](https://learn.microsoft.com/en-us/windows/win32/msi/removeexistingproducts-action)将 `RemoveExistingProducts` 放在 `InstallExecute` 后和 `InstallFinalize` 前。覆盖新版已写入且尚未完成的故障，核对事务回滚后旧版路径、登记、摘要、握手及数据。故障入口限隔离验收工件，普通候选包不携带可触发调试逻辑。升级前从旧版本的常规入口有序停机，核实进程及锁释放。升级成功后用原数据根附着，重装按相同要求复核。未真实安装或未触达中断点，不能给对应项目通过结论。

### 安装事务期间的启动互斥

按[启动职责](../../../docs/architecture/backend/platform.md#交付与运行形态)，两件发行程序均在入口保护受管安装位置。Windows 的系统调用和文件句柄守卫限 `auriga-platform`，[节点入口](../../../crates/node/src/bin/auri.rs)和[桌面入口](../../../clients/apps/desktop/src-tauri/src/bin/auri_desktop.rs)各自持有至退出。普通节点不链接桌面或调用图形接口。不更改数据目录锁、信任、原生启动参数、配对、业务协议和存储。其他平台、独立部署及开发副本保持原入口。

- 只认本进程的真实程序位置。根据规范化映像的 `Programs\Auriga\<三段版本>\auri.exe` 或 `auri-desktop.exe` 层次，定位共同安装根的上级本机应用目录。安装器用系统当前用户应用目录独立推导同一路径，核实实际登记，拒绝层次间的重解析重定向、替代目录和不一致。两版本用同一专用维护目录 `.auriga-msi-<产品族标识>`，与版本、组件和业务数据物理分离。只对该位置及该产品生效，调用者不能指定维护目录。目录存在或状态不明时，两边在读取会话、初始化身份、取得数据锁、附着、拉起和运行工作台前快速拒绝，不等待、不强停。
- 两个程序先以只读方式打开自身映像并仅允许其他读取，再判断维护目录。通过后，句柄留到进程结束。若先发现维护中，直接失败退出，不以等待点击的对话框持有映像。安装器在执行序列先预检。脚本先排入[回滚清理](https://learn.microsoft.com/en-us/windows/win32/msi/rollback-custom-actions)，随后在任何程序或快捷入口变动前，由同步延迟操作在共同位置[建立维护目录](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createdirectoryw)，再查两版的映像和占用。此时对已有程序用[冲突访问检测](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew)请求写访问且只打开现有文件，不写入数据。应用先通过检查，其只读句柄将拒绝此请求。维护先取得目录，此后直接执行任一版本也不能进入工作路径。短暂的映像载入或其他不明占用仍按原计划检查重启和延迟替换，不能单靠入口检查判断文件可安全更换。
- 外层事务和移除旧产品的内层事务各持有独立的随机标识子目录，同一个外层事务全程覆盖旧版移除、故障点和恢复。外层拒绝已有未知状态。内层仅在已核对外层升级关系和维护状态时加入，不能靠调用方属性绕过占用检查。普通流程只清理本次已取得的标识。清理未完成的受限恢复见下节。正常路径在 `InstallFinalize` 成功后清理，失败时按脚本逆序在文件、入口与登记恢复后清理。只[删除空目录](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-removedirectoryw)，内层结束时不能移除外层仍在使用的维护目录。不依赖安装 DLL 在不同操作之间驻留。拒绝占用、建标识中途失败、嵌套、回滚、重试、用户取消和正常结束分别观测。安装器在外层事务未开始时生成操作标识，再把验证后的上下文交给其自身延迟操作及配对回滚操作。若创建目录成功但未能建立自身子目录，创建者在当前操作内恢复自己刚创建的空目录。回滚未完成、系统中断后安装器尚未恢复或清理失败时，明确报告维护未完成，程序不得自行删除状态或启动混合版本。未核实安装器完成恢复、标识释放和原组合重新可用时不得通过。
- 隔离测试包在新版两件已实际写入、旧版移除前设置可观测屏障，从两版目录分别直接启动两程序并尝试快捷方式。另在旧版已移除、提交前验证新版拒绝。记录实际命中、快速拒绝、无业务进程留存、无身份和数据写入、不取得原根锁、不拉起节点及不发生握手。同名异目录对照不受影响。主动放行后分别观察成功、失败和回滚。保持原锁和连接探针与有活跃任务的相反顺序，核对原版进程在先时维护被拒且任务继续。不得用只检查安装表或只在操作前后采样代替此交错。

### 已提交或已回滚但维护标识未释放

恢复责任在原 MSI。不得由应用猜测超时、删除标识或重发安装。外层建立维护目录时，在当前用户的专用安装登记下保存一份独立的恢复记录。限该产品族、产品和包标识、调用用户、原操作、随机标识、维护目录及内外层子目录的卷和文件标识、原有与目标版本和程序摘要。产品和包身份从本次安装数据库与摘要取得，原状态从实际登记、程序、组件键和快捷入口核实。记录不参与卸载组件清理，不存数据路径或业务内容。拒绝覆盖未知记录。内层只按已核实的外层关系登记自身，不会替外层写完成结论。

外层在[提交操作](https://learn.microsoft.com/en-us/windows/win32/msi/commit-custom-actions)成功路径和脚本最后执行的[回滚操作](https://learn.microsoft.com/en-us/windows/win32/msi/rollback-custom-actions)分别记录完成方向。清理之前先持久化记录，再按所属标识清除。普通成功路径在 `InstallFinalize` 返回后才释放外层目录。回滚路径在旧组件已恢复时释放。清理失败保留记录，明确提示需以**原包**重试。逐项清理中断也要保留对剩余对象的核验依据。没有可信完成方向、状态互相冲突或系统仍需恢复时拒绝启动和清除。

另开进程用 `msiexec /i <原包> AURIGARECOVER=1` 触发专用操作。该属性仅选择恢复入口，不提供可删除的位置、执行者、原事务或完成依据。仅在新的外层 [Windows Installer 执行序列](https://learn.microsoft.com/en-us/windows/win32/msi/-msiexecute-mutex)内，文件变动及新事务启动前执行，拒绝内层调用。原序列仍在执行时不得抢占。核实包标识与本用户记录、外层完成方向、所有标识及目录实体。按该方向核实唯一完整的当前用户版本、组件键、两文件摘要、快捷入口与目标、另一版撤走，或新装回滚及完整卸载后的全部缺席。核实无占用、无未决替换或重启、无外来对象，才允许由同一包接替原清理。不能只凭进程消失、时间、目录名或单一登记判断。仅清除匹配的空标识目录、空维护目录及其核准的恢复记录。每步核实，原操作清除过的子项须与登记及当前剩余集合相符。不得递归删除，不得继续执行普通安装、维修或卸载。完成按[自定义操作返回值](https://learn.microsoft.com/en-us/windows/win32/msi/custom-action-return-values)结束序列，失败保留可再试状态并返回明确错误。

用隔离样本分别在提交、回滚已记完成方向且删标识之前中断原执行者，另各注入一次清理失败。新进程用相同包独立核实并重试，核对前后版本和数据、启动和实际附着。并测仍在途、只有内层完成、标识或包不符、未知占位、登记或文件缺失、错误摘要、占用、未决重启、重复执行和清理到一半。不能把手删、覆盖重装、重置快照或别的包当作恢复。没有完成记录的中断仍须保留门禁和故障现场。

### 事务内故障样本

按同一旧版、新版和受测程序分别制作两种隔离故障样本。早期样本在新版两件已落盘、`RemoveExistingProducts` 尚未运行时中断。后期样本必须在该动作成功并观测到旧版程序、组件登记和旧快捷方式确实撤走后、`InstallFinalize` 前触发。后者从事务记录和实际文件、登记、入口两独立侧核实。两组均用类型 19 显式失败，普通包不得含故障动作、停顿或测试开关。每组均须见到回滚执行、旧版文件和组件键、当前用户产品登记、旧入口和摘要恢复、新版程序及可用入口和登记均未残留、无待重启替换、维护目录释放。重启后再从旧入口实际附着并核实原身份与数据。缺少旧版已移除直接证据时晚期组未命中，不能用早期成功补签。

### 附着与退出

按[第 6 批验证](../verify-driver-integration-boundaries/plan.md#分别核对三种启动条件)分列首次初始化、同数据根完全退出后的常规冷启动、已有节点附着。桌面窗口与本机管理连接分别计时。保持原测量起止点、样本数、阈值和身份保护，首轮必要初始化开销依实际阶段记录。普通最后一条连接在旧暂存清理返回后结束通道，再以同一身份重连检查新暂存。对宿主停机核对每个慢端的真实帧与共同的 500 毫秒截止，不将普通断连、停机预算和附着时限混用。

按[冒烟入口](../../../clients/apps/desktop/src-tauri/src/bin/auri_desktop.rs)保留从桌面进程入口到附着完成、到首屏回调的两个累计时长。端到端总时间由父进程独立计量。三组均要核对本次测试根、节点身份和是否重复拉起，重复冷起要逐轮证明旧进程退出。分段诊断只用于定位。硬件、系统或必要安全初始化占主导时保留未达标记录、依据及建议，不反复调整生产路径，不改变稳定性、一致性或跨平台行为。

按[桌面探测](../../../clients/apps/desktop/src-tauri/src/desktop/attached_pipe.rs)和[节点核验](../../../crates/node/src/runtime.rs)实测同目录程序身份、进程映像、同一用户、同一数据根、目录锁及协议。仅锁可取得且通道无节点时允许一次拉起，持锁或握手失败均不竞争启动，不切换嵌入模式。断线只按原规则重新准入及订阅，不能重发未知结果命令。测试同目录工作台、异目录对照以及独立配对客户程序。

[平台文档](../../../docs/architecture/backend/platform.md#节点启动与桌面附着)的 500 毫秒至 1 秒重试窗口和 `AttachedClientConfig::for_paths` 的 5 秒预算不同。`3971cd72` 首次实现已采用 5 秒，普通桌面入口沿用此值。[当前连接重试](../../../clients/apps/desktop/src-tauri/src/desktop/attached_pipe.rs)首次失败先判锁与是否需要拉起，后续失败依次等待 25、50、75 毫秒，之后每次最多 75 毫秒。连接入口和查找循环各自计算截止，查找循环的起点略晚。建立通道后，[本机握手](../../../crates/client/src/local.rs)仅取得入口截止前的剩余时间。按[桌面规格](../../specs/desktop-shell/spec.md)核对有上限的指数退避和实际总时长，冷启动与热附着性能另有目标。禁止把配置值当作实测上限。保留现有产品超时和性能断言，按延迟监听、持续不可达及已就绪对照分别记录连接和握手的实际耗时，同步对当前实现的准确说明。仅对占锁用例缩短的测试预算不能证明默认路径的时限。如需变更可观察行为，单独说明影响并取得确认。

正式 Windows [桌面入口](../../../clients/apps/desktop/src-tauri/src/bin/auri_desktop.rs)使用图形子系统，初次附着失败发生在 Tauri 建窗前。现有标准错误无法证明快捷方式用户看见原因。按[桌面长期规格](../../specs/desktop-shell/spec.md)先在独立根持锁无端点、错误身份和协议不兼容三条路径取失败对照。用平台包已有 Windows 接口提供[原生提示](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-messageboxw)。普通图形启动时显示一次固定的操作提示，说明无法附着本机节点、应检查节点状态及版本。不得拼入用户路径、会话、服务端错误或其他未受信正文。关闭提示后进程失败退出。冒烟自动退出模式仍以失败状态和脱敏诊断供自动化判断。仅首次附着失败走此提示，已附着后的失联仍走原事件。实测无终端快捷方式和实际可见文本、退出、无第二个节点、无嵌入回退与不删锁。不得从返回值、标准错误或浏览器推定原生提示已验证。

### 集成 R1 修订取舍

- T01、S01。受管两入口持有映像读句柄期间，同时要求维护目录和本用户产品族维护登记都不存在。只读检测登记是否存在，读取失败同样拒绝，不解释完成方向。资格与实体仍由原包确认。删共同目录后、登记更新前及删登记失败分别用两种完成方向取证。
- T02、T06。首次登记失败只在刚建立的键句柄仍有效、无任何子项和值时补偿。已写匹配项交配对回滚，归属不清或实体异常保留现场。依据[提交操作失败时的回滚](https://learn.microsoft.com/en-us/windows/win32/msi/commit-custom-actions)及[注册表写入的可见性](https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-regflushkey)，写入提交方向后刷盘或读回失败，只有安装器的同轮外层回滚可在所有待删标识完整、尚无删除意图且原版完整还原后改记回滚。新进程接手不得变更方向。
- T04、T07、S07。恢复入口分别拒绝[普通子安装](https://learn.microsoft.com/en-us/windows/win32/msi/parentproductcode)和[升级移除的内层](https://learn.microsoft.com/en-us/windows/win32/msi/upgradingproductcode)。无线程令牌时核实当前用户并按[系统目录接口](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shgetknownfolderpath)查询当前用户路径。预检阶段只对已知文件的确定占用发专用提示，未达检查或无法判断不得据通用拒绝算命中。
- T03、S04、S06。启动观察独立于产品时限。异常退出、取消和核实失败仍按本轮受管身份分别回收窗口与节点，不依赖原失败断言再次通过。仅测试支持核实进程号及系统创建标识。Windows 用 FILETIME，Linux 用 [stat 第 22 字段](https://man7.org/linux/man-pages/man5/proc_pid_stat.5.html)，macOS 用 [proc_bsdinfo 创建时间](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/proc_info.h)。标识不足不判连续。
- T05、S02、S03、S05、S08、S09。观察器单独指定并验证运行时，不修改待测程序环境。普通窗口分首次配置列表、实际请求、关窗、重开、停机与主动恢复，分别检查两份驱动所有方法、工作目录和非敏感环境差异。核对工作台实际模型和未改项零覆写。终态以获准的实时订阅和同回合实收为据，离线账仅作交叉核对。缺真人批准时普通远程订阅保持未执行，受控组另记。不为观察增加产品开关、信任路径或权限。

### 集成 R1b 修订取舍

- T05、S02、S04。保留两件替身的原生入口限制。Windows 在启动受测进程前为本次独立验收建立匿名作业，接入[进程加入通知](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_associate_completion_port)。通知可能丢失，每阶段按[作业累计进程数](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_basic_accounting_information)复核完整性。仅保留专用副本的映像、进程号、创建时间及句柄。启动与协议记录逐件对应，含无会话和错误参数的短进程。身份或计数缺失即不能通过。停机、再次启动前及最终收尾核实全部退出。异常时限时回收本轮已核实的替身，未核实的进程不触碰。保留原失败和清理结果。
- T03、S04。Unix 后台节点另建会话，桌面进程组退出不证明它已停止。退出尝试以本轮端点、锁、对端身份和受测映像独立核实，进程枚举异常不阻止核实后的停机。连接、握手、回收、输出排空各自有界。不依据裸进程号终止。无法核实停机时保留隔离根并明确报错。用真实脱组、持锁未监听和握手无响应作反例。Unix 本机连接按既有尝试和截止语义处理[Linux 队列忙](https://man7.org/linux/man-pages/man2/connect.2.html)与[macOS 连接未就绪](https://developer.apple.com/library/archive/documentation/System/Conceptual/ManPages_iPhoneOS/man2/connect.2.html)，不放宽附着预算、准入或命令重试条件。
- T08、S03。实际平台决定非敏感环境比对项。Windows 保留四项，Unix 以该平台入口实际继承的搜索路径作对照，不给产品或测试驱动补 Windows 专用变量。仅用本轮摘要核实，不输出值。同版普通桌面另取关窗重开、两会话模型隔离及主动恢复后工作台实收。开发判别样本不可代替普通窗口。

## 出站启动参数与线缆 JSON 对照表

按[驱动一致性指南](../../../testing/guides/driver-conformance.md)比较开发构建与已安装组合。实际正文和标识只在隔离测试中逐项核对。应用参数与驱动参数分开。逐项核实观测态（Observed）与显式覆写态（Override）隔离，建会话和常规回合的未改项只能省略或为 `null`。恢复时只更新观测态。

| 入口 | 启动、握手与请求 | 不变量 |
| --- | --- | --- |
| 独立节点与客户端 | `auri` 原启动、状态与停止命令。每条控制连接首帧 `Hello` 后才可处理 `HostStatus` 等已授权命令 | 管理员不能因本机身份取得桌面角色，受管进程不能成为所有者。既有目录单节点独占，默认远程关闭 |
| 普通桌面 | 同目录发现，已有节点直接附着。未运行时按既有参数启动守护进程。重新打开经新连接核验 | 不传入模式选择、不改变用户环境和数据根，不代发原任务。关闭工作台不停止节点或驱动 |
| 受管 ACP | 按登记参数启动隔离夹具，`initialize`、`session/new`、`session/prompt {"sessionId":S,"prompt":P}`。恢复按原生代际发送 `session/resume` 或 `session/load` | 在真实接收后以可控屏障保持任务，关闭与重开窗口期间核对实例、原生会话、代际、事件及唯一终态。未改项不覆写，恢复不回填观测值 |
| 共享 Codex | 默认 `app-server --stdio`，`thread/start`、`turn/start {"threadId":T,"input":P}`、按需追加、恢复和取消 | 同一可见输入 P 的内容与顺序不变。无额外探测、重启、缓存重排、历史注入或跨会话取消 |

### 验收证据

真实 Windows 安装仅在获准的可还原隔离系统执行。使用两个普通发行候选、无开发目录依赖、独立合成账号和数据、可控时长的配套驱动。单纯启动后自然结束的短任务不能证明关窗、再次附着和维护期间的连续性。用进程创建身份、受管登记、已发生的会话事件和最后一次主动放行共同核实。只保存脱敏结果和版本校验值。

受控长回合使用[现有独立模拟程序](../../../crates/node/tests/mock_acp_harness.rs)，不把夹具放进安装包。参照[已验证的隔离配置](../../../crates/node/tests/read_only_extensions.rs)，在测试专用新数据根通过已有的 `harness-config.json` 显式选择模拟程序，保留[入口参数](../../../crates/harness-runtime/src/harness_adapter/descriptor.rs)的取值规则，记录实际命令、样本摘要和实收，不修改系统或用户的环境变量。夹具按本轮独有的合成请求在隔离区报告开始与进展，等待可验证的放行信号后完成。超时须作为失败回收，不自动判成功。普通活跃回合与待审批分开，并核实仍在运行的节点、子进程和同代后续事件。不使用外部厂商或现有账号。

同版[共享 Codex 替身](../../../crates/node/tests/mock_codex_app_server.rs)原先缺少测试宿主开关时只报告待机并退出。仅扩展两份外置测试程序和取证工具。按 `entries.agy.customProgram`、`entries.codex.customProgram` 在隔离的新根选择同版替身，各自放在私有的独立目录。真实入口分别是 `acp` 和 `app-server --stdio`，保留原参数与环境。为实收取证，另由验收工具在替身自己的专用目录创建限定合成运行的一次性说明和放行屏障，不能由请求正文指定日志或读写位置。只在匹配原入口和本轮说明时启用，其他调用保持原行为。无需产品添加测试开关、参数、覆写或环境变量。两份程序按 Windows 目标单独构建并检查导入与实际加载，不进安装包。

普通开发组合与实装组合均要实际启动外置替身。从真实接收确认同一共享进程内的两个不同会话与回合。关闭桌面、重开、核实同代继续，定向取消一条只终止对应回合，另一条仍有进度并在主动放行后完成。分别核实唯一终态、恢复不回填、未改项无覆写和持久配置不变。保留 ACP 活跃任务及待审批的独立对照。对配置未生效、待机退出、复用失败、错误取消及未实收逐项拒绝。仅用测试宿主或只跑 ACP 不能覆盖普通程序和实装时的共享协议。

## Risks / Trade-offs

系统安装工具可用不证明安装与回滚可靠。前置占用检查与文件写入之间存在竞争。除实装的正常路径外须验证竞态、运行中维护和失败回滚。无权限、目录状态或原始版本无法判明时保守拒绝。安装测试与真实账号、用户机器、自动发布严格分隔。

## Migration Plan

先验证节点和外部客户端，补齐双入口的维护互斥、失败提示和可控任务证据，最后从同版源码重建候选，组包、校验并在隔离机试装。回退以交付脚本、对应构建产物和消费者修复为单元。保留旧完整组合及原目录，按原有正常停机约束恢复。用户数据不参与版本回退，不清理真实密钥或原生会话。

## Open Questions

隔离安装环境、图形会话和两版实际安装证据是交付前提。缺失则保持未验证，不以解包或浏览器结果替代。既有附着窗口差异不在本次自行调整产品行为。

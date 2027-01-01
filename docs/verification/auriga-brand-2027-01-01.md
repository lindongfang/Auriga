# Auriga 项目图标验证

2027-01-01 · L1 · PASS

本次只接入用户提供的四份 SVG。沿用 [ADR 004](../decisions/004-architecture-pruning-and-boundaries.md) 规定的 Web/PWA 与桌面前端产物边界。

## 验收结果

| 检查项 | 实测结果 |
| --- | --- |
| 原图入库 | 用 PowerShell 的 `ZipFile.OpenRead` 和 XML 解析器核对 [共享资源目录](../../packages/auriga-ui/brand)。四个文件保留原名，除 Git 将 CRLF 规范化为 LF 外，内容与附件一致。 |
| Web 与桌面入口 | 在浏览器中通过本地 HTTP 打开两个构建入口。各自的 `auriga.svg` 均返回 HTTP 200 和 `image/svg+xml`，`Image.decode()` 成功。两端文件均与 `auriga-icon-obsidian.svg` 逐字节一致。 |
| PWA 与主题 | Web 清单图标与网页图标解析为同一 URL。桌面产物没有清单或 SW。检查了 [README](../../README.md) 的深浅色标志和两种背景下 16、36、88 像素的图标。 |
| 同名文件保护 | 在独立检查副本的两端 `public/` 中临时放入同名图标，`npm run build` 按预期退出 1 并报告两处 `conflicts with compiled output`。产物仍与共享图标一致。 |

## 命令与复核

- `npm ci --no-audit --no-fund` 和 `npm run verify` 均退出 0。依赖、格式、lint、类型、架构、密钥扫描、构建与测试八项通过。Rust 20 项、Node 15 项通过，无跳过。节点与桌面二进制冒烟通过。
- `git diff --check` 通过。三组独立复核分别检查干净构建、原图与主题、覆盖保护，均无可复现缺陷。仅涉及品牌资源、前端引用、构建复制和文档，未改动依赖、高风险目录或 CI。
- 配对页兼容性另在临时副本验证。保留并行开发中的配对页、动态清单注册和主题色，合并构建脚本，排除旧的 `apps/web/public/auriga.svg`。`npm run build` 通过，解析 HTML 和清单确认页头、标签页、PWA 均指向 `/auriga.svg`。合并两个分支时需避免重复发布该文件。

## 未执行

未测试手机真机安装或 Windows 原生程序图标。当前变更只覆盖前端及清单资源，桌面壳尚无原生打包配置。阶段 1 节点业务端到端测试尚未在本分支接入，未验证真实设备配对。

# Tasks

## 1. 统一远程节点访问操作

- [ ] 1.1 WP1 提供地址和配对码解析、签名回调及单次配对提交与查询，迁移桌面调用。同步接口文档、单测和纯远程消费者，验证 CNO-001 至 CNO-003 与 CNO-005 配对部分。
- [ ] 1.2 WP2 迁移附件下载与暂存，保留代际、安全展示和撤权处理，补充单测、接口文档、消费者与真实回环验证。核对 CNO-001、CNO-004 至 CNO-006 及 PV1 至 PV3，提交开发成果。

## 2. 集成验收与交付检视

- [ ] 2.1 WP3 独立 tester 与 reviewer 对同一干净提交验收，必需用例通过且问题闭环后更新门禁摘要。

## Workflow follow-up

- 按 openspec/config.yaml 同步 client-protocol 规格、迁移变更目录并修正引用。
- 将 CNO-001 至 CNO-006 并入 testing/suites/client-protocol/tests.md，更新需求关联与来源，复跑检查后原子归档。

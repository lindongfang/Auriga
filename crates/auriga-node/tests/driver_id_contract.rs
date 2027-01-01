#![forbid(unsafe_code)]

//! 验证 `auriga-harness::DriverRegistry` 与 `auriga-protocol::DriverId` 的驱动标识字符集契约一致。

use auriga_harness::DriverRegistry;
use auriga_protocol::DriverId;

#[test]
fn harness_registry_and_protocol_driver_id_accept_identical_ids() {
    let samples = [
        "builtin.codex",
        "builtin.pi",
        "plugin.my_custom-agent.v1",
        "",
        "   ",
        "plugin.Acme",
        "Builtin.Codex",
        "plugin/escape",
        "plugin:colon",
    ];

    for sample in samples {
        let mut registry = DriverRegistry::new();
        let registered = registry.register(sample, "Sample").is_ok();
        let parsed = DriverId::parse(sample).is_ok();
        assert_eq!(
            registered, parsed,
            "驱动标识 `{sample}` 在 Harness 注册表与 Protocol 解析结果不一致"
        );
    }
}

//! 受管进程一致性测试。每种夹具都走相同的能力、线缆和进程断言。
//! 定向运行时同时构建 `mock_acp_harness`、`mock_codex_app_server` 两个测试目标。

#[path = "driver_conformance/mod.rs"]
mod conformance;
mod support;

use conformance::{Acp, Codex, Scenario, run};

macro_rules! suite {
    ($name:ident, $fixture:ty) => {
        mod $name {
            use super::*;

            #[tokio::test]
            async fn routing_capabilities_and_restore() {
                run::<$fixture>(Scenario::Restore).await;
            }

            #[tokio::test]
            async fn approval_selection_and_cancellation() {
                run::<$fixture>(Scenario::Approval).await;
            }

            #[tokio::test]
            async fn cancel_isolated_from_sibling() {
                run::<$fixture>(Scenario::Cancel).await;
            }

            #[tokio::test]
            async fn formatting_preserves_launch_and_input() {
                for formatted in [false, true] {
                    run::<$fixture>(Scenario::Input {
                        formatted,
                        custom: false,
                    })
                    .await;
                }
            }
        }
    };
}

suite!(standard_acp, Acp);
suite!(native_codex, Codex);

#[tokio::test]
async fn declarative_acp_preserves_prefix_environment_and_input() {
    for formatted in [false, true] {
        run::<Acp>(Scenario::Input {
            formatted,
            custom: true,
        })
        .await;
    }
}

#[tokio::test]
async fn detects_false_resume_claim() {
    run::<Acp>(Scenario::FalseClaim(&["session/resume", "session/load"])).await;
}

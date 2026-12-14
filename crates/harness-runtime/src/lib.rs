//! 独立的下行驱动运行库。
pub mod external;
mod failure;
pub mod harness_adapter;
pub mod harness_guardrails;
pub use auriga_platform::redaction as logging;
pub mod login_env;
pub use auriga_harness_api as api;

mod model {
    pub use crate::external::*;
    pub use auriga_harness_api::*;
}

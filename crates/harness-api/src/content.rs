//! 结构化内容仅在消费者显式接入后传递，不自动投影到展示事件。
use crate::{BoxFuture, DriverError, OpenedHarnessSession, TurnPromptOptions, mpsc};
use std::collections::BTreeMap;

/// 原生 JSON 保留原始词法，不经浮点数或文本摘要中转。
#[derive(Clone, Eq, PartialEq)]
#[non_exhaustive]
pub enum ContentBlock {
    Text(String),
    Attachment { blob_id: String },
    Tool { call_id: String, raw_json: String },
    Extension { name: String, raw_json: String },
}

#[derive(Clone, Eq, PartialEq)]
pub struct ContentDelta {
    pub item_key: String,
    pub blocks: Vec<ContentBlock>,
    pub merge_mode: crate::DeltaMergeMode,
}

/// 由调用方显式提供有界接收通道。发送端在本轮结束时释放。
pub trait StructuredSession: Send + Sync {
    fn prompt_content<'a>(
        &'a self,
        blocks: &'a [ContentBlock],
        options: &'a TurnPromptOptions,
        output: mpsc::Sender<ContentDelta>,
    ) -> BoxFuture<'a, Result<(), DriverError>>;
}

#[derive(Clone, Copy)]
pub struct ObservedConfig<'a> {
    pub model: Option<&'a str>,
    pub permission_mode: Option<&'a str>,
    pub session_options: &'a BTreeMap<String, String>,
}

impl OpenedHarnessSession {
    #[must_use]
    pub fn observed_config(&self) -> ObservedConfig<'_> {
        ObservedConfig {
            model: self.initial_model.as_deref(),
            permission_mode: self.initial_permission_mode.as_deref(),
            session_options: &self.initial_session_options,
        }
    }
}

crate::redacted_debug!(ContentBlock, ContentDelta, ObservedConfig<'_>);

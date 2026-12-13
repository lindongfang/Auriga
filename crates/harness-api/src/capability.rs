//! 工厂静态承诺与当前连接的观测分开保存。
use std::collections::BTreeMap;

/// 每项只代表现有操作语义。分叉仅限末尾。
#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Capability {
    ForkLatest,
    List,
    Preview,
    Delete,
    Resume,
    Review,
    Effort,
    Steer,
    Revert,
    FileDiff,
    Usage,
    Approval,
    Elicitation,
    Images,
    Models,
    PermissionModes,
    Options,
    StructuredContent,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CapabilityDeclaration {
    #[default]
    Unsupported,
    Fixed,
    Negotiated,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CapabilityObservation {
    #[default]
    Unknown,
    Unsupported,
    Supported,
}

#[derive(Clone, Debug, Default)]
pub struct DriverCapabilityDeclarations(BTreeMap<Capability, CapabilityDeclaration>);
impl DriverCapabilityDeclarations {
    #[must_use]
    pub fn with(mut self, capability: Capability, declaration: CapabilityDeclaration) -> Self {
        self.0.insert(capability, declaration);
        self
    }
    #[must_use]
    pub fn get(&self, capability: Capability) -> CapabilityDeclaration {
        self.0.get(&capability).copied().unwrap_or_default()
    }
}

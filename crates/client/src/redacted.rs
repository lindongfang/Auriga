use std::fmt;
/// 敏感字符串或凭据载体脱敏包装类型：`Debug` 与 `Display` 一律只输出 `[REDACTED]`。
#[derive(Clone, Eq, PartialEq)]
pub struct Redacted<T>(pub T);

impl<T> Redacted<T> {
    /// 构造脱敏包装器。
    #[must_use]
    pub const fn new(inner: T) -> Self {
        Self(inner)
    }

    /// 访问内部原始引用（仅限向授权子进程/加密库传参时使用，严禁格式化输出）。
    #[must_use]
    pub const fn expose_secret(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

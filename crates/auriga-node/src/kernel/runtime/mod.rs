//! 插件宿主运行时节点门面与前端活跃观察者引用计数骨架。
//!
//! 边界纪律：仅通过 `auriga-harness::PluginHost` 与 `auriga-plugin-spi` 交互，
//! 严禁直接导入任何具体内置插件 crate。

use std::{collections::BTreeMap, sync::Mutex};

use auriga_harness::{GuardedPlugin, PluginHost};
use auriga_plugin_spi::{DriverId, PluginManifest};

/// 节点内插件运行时门面，统一承接能力查询与前端活跃观察者计数。
pub struct PluginRuntimeFacade {
    host: PluginHost,
    active_viewers_by_session: Mutex<BTreeMap<String, usize>>,
}

impl PluginRuntimeFacade {
    /// 使用已由 `bootstrap` 装配完毕的 `PluginHost` 构造门面。
    pub fn new(host: PluginHost) -> Self {
        Self {
            host,
            active_viewers_by_session: Mutex::default(),
        }
    }

    /// 检查给定驱动标识是否已注册。
    pub fn supports_driver(&self, driver_id: &DriverId) -> bool {
        self.host.get(driver_id).is_some()
    }

    /// 按标识获取受守卫插件只读引用。
    pub fn get_plugin(&self, driver_id: &DriverId) -> Option<&GuardedPlugin> {
        self.host.get(driver_id)
    }

    /// 按标识获取受守卫插件可变引用（供探活与状态切换）。
    pub fn get_plugin_mut(&mut self, driver_id: &DriverId) -> Option<&mut GuardedPlugin> {
        self.host.get_mut(driver_id)
    }

    /// 返回全部已注册插件清单。
    pub fn list_manifests(&self) -> Vec<&PluginManifest> {
        self.host.list_manifests()
    }

    /// 返回已注册插件总数。
    pub fn registered_plugin_count(&self) -> usize {
        self.host.len()
    }

    pub fn viewed(&self, id: &str) -> bool {
        self.active_viewers_by_session
            .lock()
            .unwrap()
            .contains_key(id)
    }

    /// 登记前端打开查看某会话，返回是否从无观察者跃迁为有观察者（用于按需开启 Pi `.jsonl` 监听）。
    pub fn attach_viewer(&self, session_id: &str) -> bool {
        let mut viewers = self.active_viewers_by_session.lock().unwrap();
        let count = viewers.entry(session_id.to_string()).or_insert(0);
        let became_observed = *count == 0;
        *count += 1;
        became_observed
    }

    /// 注销前端观察者，返回是否已归零（用于关闭按需文件监听）。
    pub fn detach_viewer(&self, session_id: &str) -> bool {
        let mut viewers = self.active_viewers_by_session.lock().unwrap();
        if let Some(count) = viewers.get_mut(session_id) {
            if *count > 1 {
                *count -= 1;
                return false;
            }
            viewers.remove(session_id);
            return true;
        }
        false
    }
}

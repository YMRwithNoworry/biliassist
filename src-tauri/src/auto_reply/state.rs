use super::models::{AutoReplySettings, MsgSource, ReplyHistory};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{watch, Mutex, RwLock};

const REPLIED_SET_FILE: &str = "replied_set.json";
const REPLIED_SET_MAX: usize = 10000;
const LIKED_SET_FILE: &str = "liked_set.json";

/// \u{81ea}\u{52a8}\u{56de}\u{590d}\u{72b6}\u{6001}\u{7ba1}\u{7406}\u{5668}
pub struct AutoReplyState {
    settings: Arc<RwLock<AutoReplySettings>>,
    history_changed: watch::Sender<()>,
    replied_set: Arc<RwLock<HashSet<String>>>,
    reply_claims: Arc<Mutex<HashSet<String>>>,
    liked_set: Arc<RwLock<HashSet<String>>>,
    data_dir: PathBuf,
}

impl AutoReplyState {
    pub fn new() -> Result<Self, String> {
        let data_dir = dirs::home_dir()
            .ok_or("\u{65e0}\u{6cd5}\u{83b7}\u{53d6}\u{7528}\u{6237}\u{76ee}\u{5f55}")?
            .join(".bilibili_account_manager");

        Self::with_data_dir(data_dir)
    }

    fn with_data_dir(data_dir: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&data_dir).map_err(|e| {
            format!(
                "\u{521b}\u{5efa}\u{6570}\u{636e}\u{76ee}\u{5f55}\u{5931}\u{8d25}: {}",
                e
            )
        })?;

        Ok(Self {
            settings: Arc::new(RwLock::new(AutoReplySettings::default())),
            history_changed: watch::Sender::new(()),
            replied_set: Arc::new(RwLock::new(HashSet::new())),
            reply_claims: Arc::new(Mutex::new(HashSet::new())),
            liked_set: Arc::new(RwLock::new(HashSet::new())),
            data_dir,
        })
    }

    #[cfg(test)]
    pub fn new_for_test(data_dir: PathBuf) -> Result<Self, String> {
        Self::with_data_dir(data_dir)
    }

    /// \u{4ece}\u{6587}\u{4ef6}\u{52a0}\u{8f7d}\u{8bbe}\u{7f6e}
    pub async fn load_settings(&self) {
        let file_path = self.data_dir.join("auto_reply_settings.json");
        if !file_path.exists() {
            return;
        }

        let json = match tokio::fs::read_to_string(&file_path).await {
            Ok(content) => content,
            Err(e) => {
                log::warn!("\u{8bfb}\u{53d6}\u{81ea}\u{52a8}\u{56de}\u{590d}\u{8bbe}\u{7f6e}\u{5931}\u{8d25}: {}", e);
                return;
            }
        };

        let loaded: AutoReplySettings = match serde_json::from_str(&json) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("\u{89e3}\u{6790}\u{81ea}\u{52a8}\u{56de}\u{590d}\u{8bbe}\u{7f6e}\u{5931}\u{8d25}: {}", e);
                return;
            }
        };

        let history_count = loaded.history.len();
        {
            let mut settings = self.settings.write().await;
            *settings = loaded;
        }
        self.persist_settings().await;
        log::info!("\u{5df2}\u{52a0}\u{8f7d}\u{81ea}\u{52a8}\u{56de}\u{590d}\u{8bbe}\u{7f6e}\u{ff0c}\u{5386}\u{53f2}\u{8bb0}\u{5f55} {} \u{6761}", history_count);
    }

    /// \u{4fdd}\u{5b58}\u{8bbe}\u{7f6e}\u{5230}\u{6587}\u{4ef6}
    pub async fn persist_settings(&self) {
        let settings = self.settings.read().await;
        let json = match serde_json::to_string(&*settings) {
            Ok(j) => j,
            Err(e) => {
                log::error!(
                    "\u{5e8f}\u{5217}\u{5316}\u{8bbe}\u{7f6e}\u{5931}\u{8d25}: {}",
                    e
                );
                return;
            }
        };
        let file_path = self.data_dir.join("auto_reply_settings.json");
        if let Err(e) = tokio::fs::write(&file_path, json).await {
            log::error!(
                "\u{4fdd}\u{5b58}\u{8bbe}\u{7f6e}\u{5230}\u{6587}\u{4ef6}\u{5931}\u{8d25}: {}",
                e
            );
        }
    }

    /// \u{66f4}\u{65b0}\u{8bbe}\u{7f6e}
    pub async fn update_settings<F, R>(&self, updater: F) -> Result<R, String>
    where
        F: FnOnce(&mut AutoReplySettings) -> R,
    {
        let mut settings = self.settings.write().await;
        let result = updater(&mut settings);
        drop(settings);
        self.persist_settings().await;
        Ok(result)
    }

    /// \u{83b7}\u{53d6}\u{8bbe}\u{7f6e}\u{526f}\u{672c}
    pub async fn get_settings(&self) -> AutoReplySettings {
        self.settings.read().await.clone()
    }

    pub(crate) fn subscribe_to_history(&self) -> watch::Receiver<()> {
        self.history_changed.subscribe()
    }

    pub(crate) async fn reply_history(&self) -> Vec<ReplyHistory> {
        self.settings.read().await.history.clone()
    }

    pub(super) async fn restore_settings(&self, restored: AutoReplySettings) -> Result<(), String> {
        self.update_settings(|settings| {
            let history_changed = settings.history != restored.history;
            *settings = restored;
            if history_changed {
                self.history_changed.send_replace(());
            }
        })
        .await
    }

    pub(crate) async fn save_preferences(
        &self,
        mut preferences: AutoReplySettings,
    ) -> Result<(), String> {
        self.update_settings(|settings| {
            preferences.history = std::mem::take(&mut settings.history);
            *settings = preferences;
        })
        .await
    }

    // ============================================================
    //  replied_set \u{6301}\u{4e45}\u{5316}\u{7ba1}\u{7406}
    // ============================================================

    fn liked_set_path(&self) -> PathBuf {
        self.data_dir.join(LIKED_SET_FILE)
    }

    fn replied_set_path(&self) -> PathBuf {
        self.data_dir.join(REPLIED_SET_FILE)
    }

    /// \u{4ece}\u{78c1}\u{76d8}\u{52a0}\u{8f7d}\u{5df2}\u{56de}\u{590d}\u{96c6}\u{5408}
    pub async fn load_replied_set(&self) {
        let file_path = self.replied_set_path();
        if !file_path.exists() {
            return;
        }

        let json = match tokio::fs::read_to_string(&file_path).await {
            Ok(content) => content,
            Err(e) => {
                log::warn!(
                    "\u{8bfb}\u{53d6}\u{5df2}\u{56de}\u{590d}\u{96c6}\u{5408}\u{5931}\u{8d25}: {}",
                    e
                );
                return;
            }
        };

        let loaded: HashSet<String> = match serde_json::from_str(&json) {
            Ok(s) => s,
            Err(e) => {
                log::warn!(
                    "\u{89e3}\u{6790}\u{5df2}\u{56de}\u{590d}\u{96c6}\u{5408}\u{5931}\u{8d25}: {}",
                    e
                );
                return;
            }
        };

        let mut set = self.replied_set.write().await;
        *set = loaded;
        let count = set.len();
        drop(set);
        log::info!("\u{5df2}\u{52a0}\u{8f7d}\u{5df2}\u{56de}\u{590d}\u{96c6}\u{5408}\u{ff0c}\u{5171} {} \u{6761}\u{8bb0}\u{5f55}", count);
    }

    /// \u{4fdd}\u{5b58}\u{5df2}\u{56de}\u{590d}\u{96c6}\u{5408}\u{5230}\u{78c1}\u{76d8}
    async fn persist_replied_set(&self) {
        let set = self.replied_set.read().await;
        let json = match serde_json::to_string(&*set) {
            Ok(j) => j,
            Err(e) => {
                log::error!("\u{5e8f}\u{5217}\u{5316}\u{5df2}\u{56de}\u{590d}\u{96c6}\u{5408}\u{5931}\u{8d25}: {}", e);
                return;
            }
        };
        let file_path = self.replied_set_path();
        if let Err(e) = tokio::fs::write(&file_path, json).await {
            log::error!("\u{4fdd}\u{5b58}\u{5df2}\u{56de}\u{590d}\u{96c6}\u{5408}\u{5230}\u{6587}\u{4ef6}\u{5931}\u{8d25}: {}", e);
        }
    }

    /// \u{68c0}\u{67e5}\u{662f}\u{5426}\u{5df2}\u{56de}\u{590d}\u{8fc7}
    pub async fn is_replied(&self, key: &str) -> bool {
        let set = self.replied_set.read().await;
        set.contains(key)
    }

    /// 为一次回复请求占用消息，防止快速通道和完整通道同时提交同一条评论。
    pub async fn try_claim_reply(&self, key: &str) -> bool {
        let mut claims = self.reply_claims.lock().await;
        if claims.contains(key) {
            return false;
        }
        if self.replied_set.read().await.contains(key) {
            return false;
        }
        claims.insert(key.to_string());
        true
    }

    /// 释放回复请求占用。失败或完成后都必须释放，后续轮询才能再次判断。
    pub async fn release_reply_claim(&self, key: &str) {
        self.reply_claims.lock().await.remove(key);
    }
    /// 批量标记为已回复，仅在集合实际变化时写入磁盘。
    pub async fn mark_replied_many(&self, keys: Vec<String>) {
        let mut changed = false;
        {
            let mut set = self.replied_set.write().await;
            if set.len() >= REPLIED_SET_MAX {
                set.clear();
                log::warn!("\u{5df2}\u{56de}\u{590d}\u{96c6}\u{5408}\u{8d85}\u{8fc7}\u{4e0a}\u{9650}({})\u{ff0c}\u{5df2}\u{6e05}\u{7a7a}", REPLIED_SET_MAX);
                changed = true;
            }
            for key in keys {
                changed |= set.insert(key);
            }
        }
        if changed {
            self.persist_replied_set().await;
        }
    }

    /// \u{4ece}\u{5386}\u{53f2}\u{8bb0}\u{5f55}\u{4e2d}\u{68c0}\u{67e5}\u{662f}\u{5426}\u{5df2}\u{56de}\u{590d}\u{8fc7}\u{67d0}\u{7528}\u{6237}\u{ff08}\u{9488}\u{5bf9}\u{79c1}\u{4fe1}/\u{5173}\u{6ce8}\u{7684}\u{964d}\u{7ea7}\u{4fdd}\u{969c}\u{ff09}
    pub async fn is_replied_in_history(
        &self,
        user_id: &str,
        user_name: &str,
        source: &MsgSource,
    ) -> bool {
        let settings = self.settings.read().await;
        settings
            .history
            .iter()
            .any(|h| (h.user == user_id || h.user == user_name) && h.source == *source)
    }

    /// \u{6dfb}\u{52a0}\u{56de}\u{590d}\u{5386}\u{53f2}\u{8bb0}\u{5f55}
    pub async fn add_history(&self, user: String, message: String, source: MsgSource) {
        let history = ReplyHistory::new(user, message, source);
        self.update_settings(|settings| {
            settings.history.insert(0, history);
            if settings.history.len() > 100 {
                settings.history.truncate(100);
            }
            self.history_changed.send_replace(());
        })
        .await
        .ok();
    }

    // ============================================================
    //  liked_set 持久化管理
    // ============================================================

    /// 从磁盘加载已点赞集合
    pub async fn load_liked_set(&self) {
        let file_path = self.liked_set_path();
        if !file_path.exists() {
            return;
        }

        let json = match tokio::fs::read_to_string(&file_path).await {
            Ok(content) => content,
            Err(e) => {
                log::warn!("读取已点赞集合失败: {}", e);
                return;
            }
        };

        let loaded: HashSet<String> = match serde_json::from_str(&json) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("解析已点赞集合失败: {}", e);
                return;
            }
        };

        let mut set = self.liked_set.write().await;
        *set = loaded;
        let count = set.len();
        drop(set);
        log::info!("已加载已点赞集合，共 {} 条记录", count);
    }

    /// 保存已点赞集合到磁盘
    async fn persist_liked_set(&self) {
        let set = self.liked_set.read().await;
        let json = match serde_json::to_string(&*set) {
            Ok(j) => j,
            Err(e) => {
                log::error!("序列化已点赞集合失败: {}", e);
                return;
            }
        };
        let file_path = self.liked_set_path();
        if let Err(e) = tokio::fs::write(&file_path, json).await {
            log::error!("保存已点赞集合到磁盘失败: {}", e);
        }
    }

    /// 检查是否已点赞过
    pub async fn is_liked(&self, key: &str) -> bool {
        let set = self.liked_set.read().await;
        set.contains(key)
    }

    /// 标记为已点赞（同时持久化到磁盘）
    pub async fn mark_liked(&self, key: String) {
        {
            let mut set = self.liked_set.write().await;
            if set.len() >= REPLIED_SET_MAX {
                set.clear();
                log::warn!("已点赞集合超过上限({})，已清空", REPLIED_SET_MAX);
            }
            set.insert(key);
        }
        self.persist_liked_set().await;
    }

    // ============================================================
    //  云同步导入导出
    // ============================================================

    /// 获取已回复集合的快照
    pub async fn get_replied_set_snapshot(&self) -> Vec<String> {
        let set = self.replied_set.read().await;
        set.iter().cloned().collect()
    }

    /// 获取已点赞集合的快照
    pub async fn get_liked_set_snapshot(&self) -> Vec<String> {
        let set = self.liked_set.read().await;
        set.iter().cloned().collect()
    }

    /// 合并导入已回复集合（并集，不覆盖已有记录）
    pub async fn merge_replied_set(&self, entries: Vec<String>) {
        let mut set = self.replied_set.write().await;
        let before = set.len();
        for key in entries {
            set.insert(key);
        }
        let added = set.len().saturating_sub(before);
        drop(set);
        if added > 0 {
            self.persist_replied_set().await;
            log::info!("合并已回复集合，新增 {} 条记录", added);
        }
    }

    /// 合并导入已点赞集合（并集，不覆盖已有记录）
    pub async fn merge_liked_set(&self, entries: Vec<String>) {
        let mut set = self.liked_set.write().await;
        let before = set.len();
        for key in entries {
            set.insert(key);
        }
        let added = set.len().saturating_sub(before);
        drop(set);
        if added > 0 {
            self.persist_liked_set().await;
            log::info!("合并已点赞集合，新增 {} 条记录", added);
        }
    }
}

/// \u{5168}\u{5c40}\u{72b6}\u{6001}\u{7ba1}\u{7406}\u{5668}\u{5b9e}\u{4f8b}
static GLOBAL_STATE: std::sync::OnceLock<Arc<AutoReplyState>> = std::sync::OnceLock::new();

/// \u{521d}\u{59cb}\u{5316}\u{5168}\u{5c40}\u{72b6}\u{6001}
pub async fn init_global_state() {
    let state = match AutoReplyState::new() {
        Ok(s) => Arc::new(s),
        Err(e) => {
            log::error!("\u{521d}\u{59cb}\u{5316}\u{72b6}\u{6001}\u{7ba1}\u{7406}\u{5668}\u{5931}\u{8d25}: {}", e);
            return;
        }
    };
    state.load_settings().await;
    state.load_replied_set().await;
    state.load_liked_set().await;
    GLOBAL_STATE.get_or_init(|| state);
}

/// \u{83b7}\u{53d6}\u{5168}\u{5c40}\u{72b6}\u{6001}\u{7ba1}\u{7406}\u{5668}
pub fn get_global_state() -> &'static Arc<AutoReplyState> {
    GLOBAL_STATE.get().expect("\u{5168}\u{5c40}\u{72b6}\u{6001}\u{672a}\u{521d}\u{59cb}\u{5316}\u{ff0c}\u{8bf7}\u{5148}\u{8c03}\u{7528} init_global_state()")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[tokio::test]
    async fn saving_preferences_keeps_replies_added_after_opening_the_editor() {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data_dir = std::env::temp_dir().join(format!("biliassist-history-{suffix}"));
        let state = AutoReplyState::new_for_test(data_dir.clone()).unwrap();
        let mut changes = state.subscribe_to_history();
        let mut draft = state.get_settings().await;
        draft.enabled = true;

        state
            .add_history("示例用户".into(), "示例回复".into(), MsgSource::Comment)
            .await;
        assert!(changes.has_changed().unwrap());
        changes.borrow_and_update();

        state.save_preferences(draft).await.unwrap();
        assert!(state.get_settings().await.enabled);
        assert_eq!(state.reply_history().await.len(), 1);
        assert!(!changes.has_changed().unwrap());

        state
            .restore_settings(AutoReplySettings::default())
            .await
            .unwrap();
        assert!(changes.has_changed().unwrap());
        assert!(state.reply_history().await.is_empty());
        let _ = std::fs::remove_dir_all(data_dir);
    }

    #[tokio::test]
    async fn reply_claims_are_exclusive_and_released() {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let data_dir = std::env::temp_dir().join(format!("biliassist-state-{suffix}"));
        let state = AutoReplyState::new_for_test(data_dir.clone()).unwrap();

        assert!(state.try_claim_reply("event-key").await);
        assert!(!state.try_claim_reply("event-key").await);
        state.release_reply_claim("event-key").await;
        assert!(state.try_claim_reply("event-key").await);
        state.release_reply_claim("event-key").await;

        state.mark_replied_many(vec!["event-key".to_string()]).await;
        assert!(!state.try_claim_reply("event-key").await);

        let _ = std::fs::remove_dir_all(data_dir);
    }
}

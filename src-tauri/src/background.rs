//! Persistent scheduling gate. Does not rewrite monitors, rules, permissions or approvals.
use crate::core;
use rusqlite::{Connection, OptionalExtension};
pub fn paused(c: &Connection) -> Result<bool, String> {
    let value: Option<String> = c
        .query_row(
            "SELECT value FROM settings WHERE key='runtime.monitoringPaused'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    value.map_or(Ok(false), |s| {
        serde_json::from_str::<bool>(&s).map_err(|_| "全部监控暂停状态无效，已阻止后台调度".into())
    })
}
pub fn set_paused(c: &Connection, paused: bool) -> Result<(), String> {
    c.execute("INSERT INTO settings VALUES('runtime.monitoringPaused',?1,?2,1) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated_at=excluded.updated_at,revision=revision+1", rusqlite::params![paused.to_string(),core::now()]).map_err(|e|e.to_string())?;
    Ok(())
}
pub fn close_target(value: &str, tray_ready: bool) -> Result<bool, String> {
    match value {
        "exit" => Ok(true),
        "tray" if tray_ready => Ok(false),
        "tray" => Err("托盘暂不可用，窗口已保留；请在设置中选择退出软件".into()),
        _ => Err("关闭窗口设置无效，窗口已保留".into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings;
    #[test]
    fn scheduling_pause_persists_independently_of_global_drafts() {
        let c = Connection::open_in_memory().unwrap();
        settings::init(&c).unwrap();
        assert!(!paused(&c).unwrap());
        set_paused(&c, true).unwrap();
        assert!(paused(&c).unwrap());
        assert_eq!(settings::get(&c).unwrap().revision, 0);
        set_paused(&c, false).unwrap();
        assert!(!paused(&c).unwrap());
        c.execute("UPDATE settings SET value='invalid'", [])
            .unwrap();
        assert!(paused(&c).is_err());
    }
    #[test]
    fn unavailable_tray_never_hides_a_window_and_legacy_preferences_remain_exitable() {
        assert!(!close_target("tray", true).unwrap());
        assert!(close_target("tray", false).is_err());
        assert!(close_target("exit", false).unwrap());
        assert!(close_target("invalid", true).is_err());
        let mut old = serde_json::to_value(settings::Settings::default()).unwrap();
        old.as_object_mut().unwrap().remove("closeBehavior");
        let settings: settings::Settings = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(settings.close_behavior, "exit");
        assert_eq!(serde_json::to_value(settings).unwrap(), old);
    }
}

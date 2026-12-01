use auditsense_shared::{ActivityEvent, WorkspaceState};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct WorkspaceStore {
    workspace_file: PathBuf,
    uploads_dir: PathBuf,
    pub state: WorkspaceState,
}

impl WorkspaceStore {
    pub fn load_or_init() -> Result<Self, String> {
        let base_dir = match std::env::var("AUDITSENSE_DATA_DIR") {
            Ok(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
            _ => PathBuf::from("data"),
        };
        Self::load_or_init_at(&base_dir)
    }

    pub fn load_or_init_at(base_dir: &Path) -> Result<Self, String> {
        let uploads_dir = base_dir.join("uploads");
        fs::create_dir_all(&uploads_dir)
            .map_err(|e| format!("Failed creating uploads directory: {e}"))?;

        let workspace_file = base_dir.join("workspace.json");
        let state = if workspace_file.exists() {
            let raw = fs::read_to_string(&workspace_file)
                .map_err(|e| format!("Failed reading workspace.json: {e}"))?;
            match serde_json::from_str::<WorkspaceState>(&raw) {
                Ok(parsed) if parsed.items.len() == 93 => parsed,
                Ok(_) => {
                    tracing::warn!("Existing workspace.json had non-93 item count; reinitializing.");
                    WorkspaceState::default()
                }
                Err(e) => {
                    tracing::warn!("Failed parsing workspace.json ({e}); reinitializing.");
                    WorkspaceState::default()
                }
            }
        } else {
            WorkspaceState::default()
        };

        let store = Self {
            workspace_file,
            uploads_dir,
            state,
        };
        if !store.workspace_file.exists() {
            store.save()?;
        }
        Ok(store)
    }

    pub fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.state)
            .map_err(|e| format!("Failed serializing workspace state: {e}"))?;
        let tmp_path = self.workspace_file.with_extension("json.tmp");
        fs::write(&tmp_path, json).map_err(|e| format!("Failed writing workspace tmp: {e}"))?;
        fs::rename(&tmp_path, &self.workspace_file)
            .map_err(|e| format!("Failed committing workspace.json: {e}"))?;
        Ok(())
    }

    pub fn save_upload_bytes(
        &self,
        ev_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, String> {
        let safe_name = sanitize_filename(filename);
        let dest = self.uploads_dir.join(format!("{ev_id}_{safe_name}"));
        fs::write(&dest, bytes).map_err(|e| format!("Failed saving uploaded evidence file: {e}"))?;
        Ok(dest)
    }

    pub fn find_upload_file(&self, ev_id: &str) -> Option<(PathBuf, String)> {
        let prefix = format!("{ev_id}_");
        let entries = fs::read_dir(&self.uploads_dir).ok()?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(orig_name) = name.strip_prefix(&prefix) {
                return Some((entry.path(), orig_name.to_string()));
            }
        }
        None
    }

    pub fn delete_upload_file(&self, ev_id: &str) {
        if let Some((path, _)) = self.find_upload_file(ev_id) {
            let _ = fs::remove_file(path);
        }
    }

    pub fn push_activity(
        &mut self,
        title: impl Into<String>,
        detail: impl Into<String>,
        actor: impl Into<String>,
    ) {
        let ev = ActivityEvent {
            id: format!("ACT-{}", epoch_millis()),
            title: title.into(),
            detail: detail.into(),
            actor: actor.into(),
            timestamp: format_utc_timestamp(),
        };
        self.state.activity.insert(0, ev);
        if self.state.activity.len() > 30 {
            self.state.activity.truncate(30);
        }
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("evidence.bin");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "evidence.bin".to_string()
    } else {
        cleaned
    }
}

pub fn epoch_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub fn format_utc_date() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{d:02}/{m:02}/{y:04}")
}

pub fn format_utc_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let (y, m, d) = civil_from_days(days);
    format!("{d:02}/{m:02}/{y:04} {hour:02}:{min:02} UTC")
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_persists_workspace_and_activity_roundtrip() {
        let dir = std::env::temp_dir().join(format!("auditsense_store_test_{}", epoch_millis()));
        let mut store = WorkspaceStore::load_or_init_at(&dir).unwrap();
        assert_eq!(store.state.items.len(), 93);
        store.push_activity("Test Event", "Details here", "John Auditor");
        let saved_path = store
            .save_upload_bytes("EV-99", "../secret report.txt", b"hello evidence")
            .unwrap();
        assert!(saved_path.exists());
        store.save().unwrap();

        let reloaded = WorkspaceStore::load_or_init_at(&dir).unwrap();
        assert_eq!(reloaded.state.activity.len(), 1);
        assert_eq!(reloaded.state.activity[0].title, "Test Event");
        assert!(reloaded.find_upload_file("EV-99").is_some());

        reloaded.delete_upload_file("EV-99");
        assert!(reloaded.find_upload_file("EV-99").is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}

use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use crate::model::{AppSettings, ConfigData, ShortcutGroup};

/// Resolves relative paths against the executable's directory for full portability.
#[derive(Debug, Clone)]
pub struct PathResolver {
    base_dir: PathBuf,
    base_components_lower: Vec<String>,
}

impl PathResolver {
    pub fn from_current_exe() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        Self::new(exe_dir)
    }

    pub fn new(base_dir: PathBuf) -> Self {
        let normalized = normalize_path_lexical(&base_dir);
        let base_path = PathBuf::from(&normalized);
        let base_components_lower = path_components_lower(&base_path);
        Self {
            base_dir: base_path,
            base_components_lower,
        }
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Converts an absolute path under `base_dir` to a relative storage path;
    /// paths outside `base_dir` stay absolute.
    /// Compares path components case-insensitively without slicing by lowercased byte offsets.
    pub fn to_storage_path(&self, raw: &str) -> String {
        let trimmed = raw.trim().trim_matches('"');
        if trimmed.is_empty() {
            return String::new();
        }
        let abs = self.resolve(trimmed);
        let abs_path = Path::new(&abs);
        let abs_comps_orig = path_components_raw(abs_path);
        let abs_comps_lower: Vec<String> =
            abs_comps_orig.iter().map(|c| c.to_lowercase()).collect();

        if !self.base_components_lower.is_empty()
            && abs_comps_lower.len() >= self.base_components_lower.len()
            && abs_comps_lower[..self.base_components_lower.len()] == self.base_components_lower[..]
        {
            let tail = &abs_comps_orig[self.base_components_lower.len()..];
            if tail.is_empty() {
                return ".".to_string();
            }
            if !tail.iter().any(|c| c == "..") {
                return tail.join("\\");
            }
        }
        abs
    }

    /// Expands a stored path (relative or absolute) to a normalized absolute path.
    pub fn resolve(&self, stored: &str) -> String {
        let trimmed = stored.trim().trim_matches('"');
        if trimmed.is_empty() {
            return String::new();
        }
        let mut s = trimmed.replace('/', "\\");
        if s.len() == 2 && s.as_bytes()[1] == b':' {
            s.push('\\');
        }
        let p = Path::new(&s);
        let combined = if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.base_dir.join(p)
        };
        normalize_path_lexical(&combined)
    }

    /// Normalizes user-entered path (may include quotes or be relative).
    pub fn normalize_user_input(&self, input: &str) -> Option<String> {
        let trimmed = input.trim().trim_matches('"');
        if trimmed.is_empty() {
            return None;
        }
        let resolved = self.resolve(trimmed);
        if resolved.is_empty() {
            None
        } else {
            Some(resolved)
        }
    }
}

fn path_components_raw(path: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str().to_string_lossy().to_string()),
            Component::RootDir => out.push("\\".to_string()),
            Component::CurDir => {}
            Component::ParentDir => out.push("..".to_string()),
            Component::Normal(s) => out.push(s.to_string_lossy().to_string()),
        }
    }
    out
}

fn path_components_lower(path: &Path) -> Vec<String> {
    path_components_raw(path)
        .into_iter()
        .map(|s| s.to_lowercase())
        .collect()
}

fn normalize_path_lexical(path: &Path) -> String {
    let mut stack: Vec<String> = Vec::new();
    let mut prefix = String::new();
    let mut has_root = false;

    for comp in path.components() {
        match comp {
            Component::Prefix(p) => {
                prefix = p.as_os_str().to_string_lossy().to_string();
            }
            Component::RootDir => {
                has_root = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                stack.pop();
            }
            Component::Normal(s) => {
                stack.push(s.to_string_lossy().to_string());
            }
        }
    }

    let mut out = String::new();
    if !prefix.is_empty() {
        out.push_str(&prefix);
    }
    if has_root {
        out.push('\\');
    }
    out.push_str(&stack.join("\\"));
    if out.len() == 2 && out.as_bytes()[1] == b':' {
        out.push('\\');
    }
    out
}

/// Portable JSON store: prefers `exe_dir/<file>`, falls back to `%APPDATA%\ShortcutManager\<file>`.
pub struct PortableStore {
    file_name: String,
    file_path: PathBuf,
    is_portable: bool,
    pub fell_back_to_appdata: bool,
}

impl PortableStore {
    #[cfg(test)]
    pub fn new(base_dir: &Path, file_name: &str) -> Self {
        Self::with_writability(base_dir, file_name, can_write_dir(base_dir))
    }

    /// Creates a store using a pre-checked directory writability result (avoids duplicate disk probes).
    pub fn with_writability(base_dir: &Path, file_name: &str, dir_writable: bool) -> Self {
        let portable_path = base_dir.join(file_name);
        if dir_writable {
            Self {
                file_name: file_name.to_string(),
                file_path: portable_path,
                is_portable: true,
                fell_back_to_appdata: false,
            }
        } else {
            let roaming = roaming_path(file_name);
            if let Some(parent) = roaming.parent() {
                let _ = fs::create_dir_all(parent);
            }
            // Seed roaming store from existing read-only portable config if roaming doesn't exist yet
            if !roaming.exists() && portable_path.exists() {
                let _ = fs::copy(&portable_path, &roaming);
            }
            Self {
                file_name: file_name.to_string(),
                file_path: roaming,
                is_portable: false,
                fell_back_to_appdata: false,
            }
        }
    }

    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    pub fn load<T: DeserializeOwned>(&self) -> Option<T> {
        if !self.file_path.exists() {
            return None;
        }
        let text = match fs::read_to_string(&self.file_path) {
            Ok(t) => t,
            Err(_) => return None,
        };
        let stripped = text.trim_start_matches('\u{feff}');
        match serde_json::from_str::<T>(stripped) {
            Ok(val) => Some(val),
            Err(_) => {
                // Backup corrupted file instead of silently overwriting user data
                let mut bak = self.file_path.as_os_str().to_os_string();
                bak.push(".bak");
                let _ = fs::copy(&self.file_path, PathBuf::from(bak));
                None
            }
        }
    }

    pub fn save<T: Serialize>(&mut self, data: &T) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(data)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        match write_atomic(&self.file_path, json.as_bytes()) {
            Ok(()) => Ok(()),
            Err(_) if self.is_portable => {
                let roaming = roaming_path(&self.file_name);
                if let Some(parent) = roaming.parent() {
                    fs::create_dir_all(parent)?;
                }
                write_atomic(&roaming, json.as_bytes())?;
                self.file_path = roaming;
                self.is_portable = false;
                self.fell_back_to_appdata = true;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}

#[derive(Serialize)]
struct ConfigDataRef<'a> {
    version: u32,
    groups: &'a [ShortcutGroup],
}

pub fn load_config(store: &PortableStore) -> Vec<ShortcutGroup> {
    if let Some(cfg) = store.load::<ConfigData>() {
        if !cfg.groups.is_empty() {
            return cfg.groups;
        }
    }
    ConfigData::default().groups
}

pub fn save_config(store: &mut PortableStore, groups: &[ShortcutGroup]) -> std::io::Result<()> {
    let cfg = ConfigDataRef { version: 2, groups };
    store.save(&cfg)
}

pub fn load_settings(store: &PortableStore) -> AppSettings {
    let mut s = store.load::<AppSettings>().unwrap_or_default();
    s.normalize();
    s
}

pub fn save_settings(store: &mut PortableStore, settings: &AppSettings) -> std::io::Result<()> {
    store.save(settings)
}

fn roaming_path(file_name: &str) -> PathBuf {
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    appdata.join("ShortcutManager").join(file_name)
}

pub fn is_dir_writable(dir: &Path) -> bool {
    can_write_dir(dir)
}

fn can_write_dir(dir: &Path) -> bool {
    let probe = dir.join(format!(".sm_probe_{}.tmp", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp_os);

    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }

    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let src: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let res = unsafe {
        MoveFileExW(
            PCWSTR(src.as_ptr()),
            PCWSTR(dst.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if let Err(err) = res {
        let _ = fs::remove_file(&tmp);
        return Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            err.to_string(),
        ));
    }
    Ok(())
}

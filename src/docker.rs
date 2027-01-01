use std::{fs, io::ErrorKind, path::Path};

pub fn requires_hyperv() -> Result<bool, String> {
    let Some(roaming) = std::env::var_os("APPDATA") else {
        return Err("无法定位当前用户的应用数据目录，无法读取 Docker 后端设置。".into());
    };
    read_settings(&Path::new(&roaming).join("Docker"))
}

fn read_settings(directory: &Path) -> Result<bool, String> {
    for name in ["settings-store.json", "settings.json"] {
        let path = directory.join(name);
        match fs::read_to_string(&path) {
            Ok(contents) => return parse_settings(&contents),
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!(
                    "无法读取 Docker 设置 {}。\n{error}",
                    path.display()
                ));
            }
        }
    }
    Ok(false)
}

fn parse_settings(contents: &str) -> Result<bool, String> {
    let settings: serde_json::Value = serde_json::from_str(contents.trim_start_matches('\u{feff}'))
        .map_err(|error| format!("Docker 设置文件无法解析。\n{error}"))?;
    let object = settings
        .as_object()
        .ok_or("Docker 设置文件应包含 JSON 对象，请检查 Docker 设置。")?;
    match object
        .get("WslEngineEnabled")
        .or_else(|| object.get("wslEngineEnabled"))
    {
        Some(serde_json::Value::Bool(enabled)) => Ok(!enabled),
        None => Ok(false),
        _ => Err("无法识别 Docker 的 WSL 引擎设置，请检查 Docker 设置。".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_both_docker_settings_formats() {
        for key in ["WslEngineEnabled", "wslEngineEnabled"] {
            assert!(parse_settings(&format!(r#"{{"{key}":false}}"#)).unwrap());
            assert!(!parse_settings(&format!(r#"{{"{key}":true}}"#)).unwrap());
        }
    }

    #[test]
    fn accepts_bom_and_defaults_to_wsl_when_backend_is_unspecified() {
        assert!(parse_settings("\u{feff}{\"WslEngineEnabled\":false}").unwrap());
        assert!(!parse_settings(r#"{"SettingsVersion":44}"#).unwrap());
    }

    #[test]
    fn invalid_settings_are_reported() {
        for contents in ["{", "null", "[]", r#"{"WslEngineEnabled":"false"}"#] {
            assert!(parse_settings(contents).is_err(), "{contents}");
        }
    }

    #[test]
    fn current_settings_take_precedence_and_legacy_files_are_supported() {
        let directory = std::env::temp_dir().join(format!(
            "virtual-switch-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        assert!(!read_settings(&directory).unwrap());
        fs::write(
            directory.join("settings.json"),
            r#"{"wslEngineEnabled":false}"#,
        )
        .unwrap();
        assert!(read_settings(&directory).unwrap());
        fs::write(
            directory.join("settings-store.json"),
            r#"{"WslEngineEnabled":true}"#,
        )
        .unwrap();
        assert!(!read_settings(&directory).unwrap());
        fs::write(directory.join("settings-store.json"), "{").unwrap();
        assert!(read_settings(&directory).is_err());
        fs::remove_file(directory.join("settings-store.json")).unwrap();
        fs::remove_file(directory.join("settings.json")).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}

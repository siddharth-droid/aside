//! Credential storage in Windows Credential Manager.
//! Keeps legacy target names for DeepSeek, Gemini, Vision and Tavily so existing keys keep working.

const DEEPSEEK_TARGET: &str = "com.sidha.aside/deepseek_api_key";
const TAVILY_TARGET: &str = "com.sidha.aside/tavily_api_key";
const GEMINI_TARGET: &str = "com.sidha.aside/gemini_api_key";
const VISION_TARGET: &str = "com.sidha.aside/vision_api_key";
const OPENAI_TARGET: &str = "com.sidha.aside/openai_api_key";
const ANTHROPIC_TARGET: &str = "com.sidha.aside/anthropic_api_key";
const GROK_TARGET: &str = "com.sidha.aside/grok_api_key";
const OPENROUTER_TARGET: &str = "com.sidha.aside/openrouter_api_key";
const CUSTOM_TARGET: &str = "com.sidha.aside/custom_api_key";
const GROQ_TARGET: &str = "com.sidha.aside/groq_api_key";
const ELEVENLABS_TARGET: &str = "com.sidha.aside/elevenlabs_api_key";

fn target_for(provider: &str) -> Result<&'static str, String> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "deepseek" => Ok(DEEPSEEK_TARGET),
        "gemini" => Ok(GEMINI_TARGET),
        "openai" => Ok(OPENAI_TARGET),
        "anthropic" => Ok(ANTHROPIC_TARGET),
        "grok" => Ok(GROK_TARGET),
        "openrouter" => Ok(OPENROUTER_TARGET),
        "custom" => Ok(CUSTOM_TARGET),
        "groq" => Ok(GROQ_TARGET),
        "elevenlabs" => Ok(ELEVENLABS_TARGET),
        "vision" => Ok(VISION_TARGET),
        "tavily" => Ok(TAVILY_TARGET),
        other => Err(format!("Unknown provider: {other}")),
    }
}

pub fn read_provider_key(provider: &str) -> Option<String> {
    let target = target_for(provider).ok()?;
    platform::read(target).ok().flatten()
}

pub fn read_vision_key() -> Option<String> {
    platform::read(VISION_TARGET).ok().flatten()
}

pub fn read_tavily_key() -> Option<String> {
    platform::read(TAVILY_TARGET).ok().flatten()
}

fn mcp_target(server_id: &str) -> Result<String, String> {
    let clean: String = server_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(48)
        .collect();
    if clean.is_empty() {
        return Err("Invalid MCP server ID.".into());
    }
    Ok(format!("com.sidha.aside/mcp_token_{clean}"))
}

pub fn read_mcp_token(server_id: &str) -> Option<String> {
    let target = mcp_target(server_id).ok()?;
    platform::read(&target).ok().flatten()
}

pub fn save_mcp_token(server_id: &str, token: &str) -> Result<(), String> {
    let target = mcp_target(server_id)?;
    save(&target, token)
}

pub fn remove_mcp_token(server_id: &str) -> Result<(), String> {
    let target = mcp_target(server_id)?;
    platform::delete(&target)
}

fn save(target: &str, key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Enter a key.".into());
    }
    platform::write(target, key)
}

#[tauri::command]
pub fn get_provider_key_status(provider: String) -> Result<bool, String> {
    let target = target_for(&provider)?;
    platform::read(target).map(|key| key.is_some())
}

#[tauri::command]
pub fn save_provider_key(provider: String, key: String) -> Result<(), String> {
    let target = target_for(&provider)?;
    save(target, &key)
}

#[tauri::command]
pub fn remove_provider_key(provider: String) -> Result<(), String> {
    let target = target_for(&provider)?;
    platform::delete(target)
}

#[tauri::command]
pub fn get_deepseek_key_status() -> Result<bool, String> {
    platform::read(DEEPSEEK_TARGET).map(|key| key.is_some())
}

#[tauri::command]
pub fn save_deepseek_key(key: String) -> Result<(), String> {
    save(DEEPSEEK_TARGET, &key)
}

#[tauri::command]
pub fn remove_deepseek_key() -> Result<(), String> {
    platform::delete(DEEPSEEK_TARGET)
}

#[tauri::command]
pub fn get_gemini_key_status() -> Result<bool, String> {
    platform::read(GEMINI_TARGET).map(|key| key.is_some())
}

#[tauri::command]
pub fn save_gemini_key(key: String) -> Result<(), String> {
    save(GEMINI_TARGET, &key)
}

#[tauri::command]
pub fn remove_gemini_key() -> Result<(), String> {
    platform::delete(GEMINI_TARGET)
}

#[tauri::command]
pub fn get_vision_key_status() -> Result<bool, String> {
    platform::read(VISION_TARGET).map(|key| key.is_some())
}

#[tauri::command]
pub fn save_vision_key(key: String) -> Result<(), String> {
    save(VISION_TARGET, &key)
}

#[tauri::command]
pub fn remove_vision_key() -> Result<(), String> {
    platform::delete(VISION_TARGET)
}

#[tauri::command]
pub fn get_tavily_key_status() -> Result<bool, String> {
    platform::read(TAVILY_TARGET).map(|key| key.is_some())
}

#[tauri::command]
pub fn save_tavily_key(key: String) -> Result<(), String> {
    save(TAVILY_TARGET, &key)
}

#[tauri::command]
pub fn remove_tavily_key() -> Result<(), String> {
    platform::delete(TAVILY_TARGET)
}

#[cfg(windows)]
mod platform {
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::Security::Credentials::{
        CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
        CredDeleteW, CredFree, CredReadW, CredWriteW,
    };
    use windows::core::{HSTRING, PWSTR};

    fn is_not_found(err: &windows::core::Error) -> bool {
        err.code() == ERROR_NOT_FOUND.to_hresult()
    }

    pub fn read(target: &str) -> Result<Option<String>, String> {
        let target = HSTRING::from(target);
        let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
        unsafe {
            if let Err(err) = CredReadW(&target, CRED_TYPE_GENERIC, None, &mut credential) {
                if is_not_found(&err) {
                    return Ok(None);
                }
                return Err(format!(
                    "Couldn't read the key from Windows Credential Manager (error 0x{:08X}).",
                    err.code().0
                ));
            }
            let blob = std::slice::from_raw_parts(
                (*credential).CredentialBlob,
                (*credential).CredentialBlobSize as usize,
            );
            let units: Vec<u16> = blob
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            let key = String::from_utf16_lossy(&units);
            CredFree(credential as *const _);
            Ok(Some(key).filter(|key| !key.is_empty()))
        }
    }

    pub fn write(target: &str, key: &str) -> Result<(), String> {
        let mut blob: Vec<u8> = key.encode_utf16().flat_map(u16::to_le_bytes).collect();
        if blob.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err("The key is too long.".into());
        }
        let mut target: Vec<u16> = target.encode_utf16().chain([0]).collect();
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        let result = unsafe { CredWriteW(&credential, 0) };
        blob.fill(0);
        result.map_err(|err| {
            format!(
                "Couldn't save the key to Windows Credential Manager (error 0x{:08X}).",
                err.code().0
            )
        })
    }

    pub fn delete(target: &str) -> Result<(), String> {
        let target = HSTRING::from(target);
        match unsafe { CredDeleteW(&target, CRED_TYPE_GENERIC, None) } {
            Ok(()) => Ok(()),
            Err(err) if is_not_found(&err) => Ok(()),
            Err(err) => Err(format!(
                "Couldn't remove the key from Windows Credential Manager (error 0x{:08X}).",
                err.code().0
            )),
        }
    }
}

#[cfg(not(windows))]
mod platform {
    const UNSUPPORTED: &str = "Saving the key is only supported on Windows.";

    pub fn read(_target: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    pub fn write(_target: &str, _key: &str) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }

    pub fn delete(_target: &str) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
}

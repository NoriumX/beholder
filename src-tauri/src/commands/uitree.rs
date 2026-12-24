use crate::state::AppState;
use base64::Engine;
use bh_device::CommandRunner;
use bh_screenmap::tree::{parse_tree, UiNode};
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
pub struct UiSnapshot {
    roots: Vec<UiNode>,
    screen: Option<Screen>,
}

#[derive(Serialize)]
pub struct Screen {
    src: String,
    width: u32,
    height: u32,
}

pub(super) fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let read = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some((read(16), read(20)))
}

pub fn save_screen(runner: &impl CommandRunner, serial: &str, file: &std::path::Path) -> Option<Vec<u8>> {
    let out = runner.run_to_file(&["-s", serial, "exec-out", "screencap -p"], file).ok()?;
    let bytes = if out.success { std::fs::read(file).ok() } else { None };
    bytes.filter(|b| png_size(b).is_some())
}

pub fn read_tree(runner: &std::sync::Arc<bh_device::RealRunner>, serial: &str) -> Result<Vec<UiNode>, String> {
    let xml = crate::taps::hierarchy_xml(runner, serial)?;
    let roots = parse_tree(&xml);
    if roots.is_empty() {
        let raw: String = xml.trim().chars().take(500).collect();
        return Err(format!("unreadable UI dump: {raw}"));
    }
    Ok(roots)
}

fn screen(runner: &impl CommandRunner, serial: &str) -> Option<Screen> {
    let file = std::env::temp_dir().join(format!("beholder-uitree-{}.png", std::process::id()));
    let bytes = save_screen(runner, serial, &file);
    let _ = std::fs::remove_file(&file);
    let bytes = bytes?;
    let (width, height) = png_size(&bytes)?;
    let src = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes));
    Some(Screen { src, width, height })
}

#[tauri::command]
pub async fn ui_tree(state: State<'_, AppState>, serial: String) -> Result<UiSnapshot, String> {
    let runner = state.get_runner().await.map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || {
        let roots = read_tree(&runner, &serial)?;
        let screen = screen(runner.as_ref(), &serial);
        Ok(UiSnapshot { roots, screen })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_size_reads_the_header_and_rejects_other_bytes() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1080u32.to_be_bytes());
        png.extend_from_slice(&2400u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((1080, 2400)));
        assert_eq!(png_size(b"not a png at all, just text"), None);
    }
}

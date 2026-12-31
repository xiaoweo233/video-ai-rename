//! Safe approval (rename + NFO + SRT) and undo. Never overwrites an existing file.

use crate::config::{temp_dir, unique_id};
use crate::dto::{RenameRequest, Suggestion};
use crate::naming::clean;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, PartialEq, Debug)]
struct Identity {
    size: u64,
    modified_nanos: u128,
}

fn identity(path: &Path) -> Result<Identity, String> {
    let meta = fs::metadata(path).map_err(|e| format!("读取文件信息失败：{e}（{}）", path.display()))?;
    if !meta.is_file() {
        return Err("目标不是文件".into());
    }
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Ok(Identity { size: meta.len(), modified_nanos: modified })
}

#[derive(Clone)]
struct UndoRecord {
    original: String,
    target: String,
    expected: Identity,
    nfo: Option<String>,
    srt: Option<(String, Identity)>,
}

fn undo_store() -> &'static Mutex<HashMap<String, UndoRecord>> {
    static STORE: OnceLock<Mutex<HashMap<String, UndoRecord>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn win_error_message(code: u32) -> &'static str {
    match code {
        2 => "文件不存在",
        3 => "路径不存在",
        5 => "拒绝访问（权限/被占用/只读属性）",
        17 => "跨卷移动失败",
        32 => "文件被其它程序占用",
        183 => "目标文件已存在",
        _ => "未知错误",
    }
}

#[cfg(windows)]
fn move_exact(from: &Path, to: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn MoveFileExW(a: *const u16, b: *const u16, flags: u32) -> i32;
        fn GetLastError() -> u32;
    }
    let a = from.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    let b = to.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    let ok = unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        Err(format!(
            "Windows 更名失败：{}（错误码 {code}），源 {} → 目标 {}",
            win_error_message(code),
            from.display(),
            to.display()
        ))
    } else {
        Ok(())
    }
}

fn staging_tmp_path() -> PathBuf {
    let dir = temp_dir();
    if fs::create_dir_all(&dir).is_ok() {
        dir
    } else {
        std::env::temp_dir()
    }
    .join(format!(".vair-{}.tmp", unique_id()))
}

fn io_error_hint(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => format!("{}（错误码 {code}）", win_error_message(code as u32)),
        None => e.to_string(),
    }
}

#[cfg(windows)]
fn copy_then_delete(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err("目标文件已存在".into());
    }
    let mut src = fs::File::open(from).map_err(|e| format!("读取源文件失败：{}（{}）", io_error_hint(&e), from.display()))?;
    let mut dst = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(|e| format!("创建目标文件失败：{}（目标 {}）", io_error_hint(&e), to.display()))?;
    let copied = std::io::copy(&mut src, &mut dst).and_then(|_| dst.sync_all());
    drop(dst);
    if let Err(e) = copied {
        let _ = fs::remove_file(to);
        return Err(format!("复制文件内容失败：{}", io_error_hint(&e)));
    }
    if let Err(e) = fs::remove_file(from) {
        let _ = fs::remove_file(to);
        return Err(format!("删除源文件失败：{}（{}）", io_error_hint(&e), from.display()));
    }
    Ok(())
}

#[cfg(windows)]
#[allow(clippy::permissions_set_readonly_false)] // Windows: clear the read-only attribute before moving.
pub fn safe_move(from: &Path, to: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::metadata(from)
        && meta.permissions().readonly() {
            let mut p = meta.permissions();
            p.set_readonly(false);
            let _ = fs::set_permissions(from, p);
        }
    match move_exact(from, to) {
        Ok(()) => Ok(()),
        Err(first) => match copy_then_delete(from, to) {
            Ok(()) => Ok(()),
            Err(second) => Err(format!("{first}；回退复制也失败：{second}")),
        },
    }
}

#[cfg(not(windows))]
pub fn safe_move(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err("目标文件已存在".into());
    }
    fs::rename(from, to).map_err(|e| e.to_string())
}

fn xml_escape(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(*c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}'))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn build_nfo(req: &RenameRequest, suggestion: &Suggestion) -> String {
    let runtime = (req.duration / 60.0) as u64;
    let processed_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| format!("{:.3}", d.as_secs_f64()))
        .unwrap_or_else(|_| "0.000".into());
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<movie>\n");
    s.push_str(&format!("    <title>{}</title>\n", xml_escape(&suggestion.title)));
    s.push_str(&format!("    <plot>{}</plot>\n", xml_escape(&suggestion.plot)));
    s.push_str(&format!("    <runtime>{}</runtime>\n", runtime));
    s.push_str(&format!("    <originaltitle>{}</originaltitle>\n", xml_escape(&req.file_name)));
    if let Some(m) = &req.media {
        s.push_str("    <fileinfo>\n        <streamdetails>\n            <video>\n");
        s.push_str(&format!(
            "                <codec>{}</codec>\n                <width>{}</width>\n                <height>{}</height>\n                <framerate>{}</framerate>\n                <bitrate>{}</bitrate>\n                <pixfmt>{}</pixfmt>\n                <profile>{}</profile>\n                <durationinseconds>{}</durationinseconds>\n                <aspect>{}</aspect>\n                <colorspace>{}</colorspace>\n                <colorrange>{}</colorrange>\n                <colortransfer>{}</colortransfer>\n                <colorprimaries>{}</colorprimaries>\n                <level>{}</level>\n                <scantype>{}</scantype>\n",
            xml_escape(&m.video_codec),
            m.width,
            m.height,
            xml_escape(&m.framerate),
            xml_escape(&m.video_bitrate),
            xml_escape(&m.pix_fmt),
            xml_escape(&m.profile),
            m.video_duration.round() as u64,
            xml_escape(&m.aspect),
            xml_escape(&m.color_space),
            xml_escape(&m.color_range),
            xml_escape(&m.color_transfer),
            xml_escape(&m.color_primaries),
            xml_escape(&m.level),
            xml_escape(&m.scan_type)
        ));
        s.push_str("            </video>\n            <audio>\n");
        s.push_str(&format!(
            "                <codec>{}</codec>\n                <channels>{}</channels>\n                <samplerate>{}</samplerate>\n                <channellayout>{}</channellayout>\n                <language>{}</language>\n                <bitrate>{}</bitrate>\n",
            xml_escape(&m.audio_codec),
            m.audio_channels,
            xml_escape(&m.sample_rate),
            xml_escape(&m.channel_layout),
            xml_escape(&m.audio_language),
            xml_escape(&m.audio_bitrate)
        ));
        s.push_str("            </audio>\n        </streamdetails>\n    </fileinfo>\n");
    }
    for tag in &suggestion.tags {
        s.push_str(&format!("    <tag>{}</tag>\n", xml_escape(tag)));
    }
    s.push_str(&format!(
        "    <hammy version=\"1\">\n        <status>ok</status>\n        <processed_at>{processed_at}</processed_at>\n        <thumb_time>00:00:00</thumb_time>\n    </hammy>\n</movie>\n"
    ));
    s
}

pub fn approve(req: &RenameRequest) -> Result<Value, String> {
    let source = Path::new(&req.path);
    let original_meta = identity(source).map_err(|_| "源文件不存在或已被修改，请重新导入".to_string())?;
    let _ = original_meta;
    let stem = clean(&req.suggestion.proposed_name, 180);
    if stem.is_empty() {
        return Err("建议文件名无效".into());
    }
    let ext = source.extension().ok_or("视频扩展名丢失")?;
    let mut target = source.with_file_name(format!("{}.{}", stem, ext.to_string_lossy()));
    let same_name = target == source;
    let subtitle = if req.enable_srt { req.subtitle.clone().filter(|s| !s.trim().is_empty()) } else { None };
    if !same_name {
        let mut num = 1u32;
        while target.exists()
            || (target.with_extension("nfo").exists() && req.enable_nfo)
            || (target.with_extension("srt").exists() && subtitle.is_some())
        {
            target = source.with_file_name(format!("{}_{}.{}", stem, num, ext.to_string_lossy()));
            num += 1;
            if num > 10_000 {
                return Err("目标文件名冲突过多".into());
            }
        }
    }
    let nfo = target.with_extension("nfo");
    let srt = target.with_extension("srt");
    if same_name {
        if req.enable_nfo {
            let _ = fs::remove_file(&nfo);
        }
        if subtitle.is_some() {
            let _ = fs::remove_file(&srt);
        }
    }
    let has_subtitle = subtitle.is_some();
    let mut staged_srt: Option<PathBuf> = None;
    if let Some(text) = subtitle {
        let tmp = staging_tmp_path();
        fs::write(&tmp, text).map_err(|e| format!("字幕暂存失败：{}（临时文件 {}）", io_error_hint(&e), tmp.display()))?;
        staged_srt = Some(tmp);
    }
    let mut staged_nfo: Option<PathBuf> = None;
    if req.enable_nfo {
        let tmp = staging_tmp_path();
        if let Err(e) = fs::write(&tmp, build_nfo(req, &req.suggestion)) {
            if let Some(p) = &staged_srt {
                let _ = fs::remove_file(p);
            }
            return Err(format!("NFO 暂存失败：{}（临时文件 {}）", io_error_hint(&e), tmp.display()));
        }
        staged_nfo = Some(tmp);
    }
    if !same_name
        && let Err(e) = safe_move(source, &target) {
            if let Some(tmp) = &staged_nfo {
                let _ = fs::remove_file(tmp);
            }
            if let Some(tmp) = &staged_srt {
                let _ = fs::remove_file(tmp);
            }
            return Err(e);
        }
    if let Some(tmp) = &staged_nfo
        && let Err(e) = safe_move(tmp, &nfo) {
            let recovery = if same_name { Ok(()) } else { safe_move(&target, source) };
            if let Some(p) = &staged_srt {
                let _ = fs::remove_file(p);
            }
            let _ = fs::remove_file(tmp);
            return Err(format!(
                "NFO 提交失败：{e}；视频恢复：{}",
                if recovery.is_ok() { "成功" } else { "失败，请手工检查残留文件" }
            ));
        }
    if let Some(tmp) = &staged_srt
        && let Err(e) = safe_move(tmp, &srt) {
            let _ = fs::remove_file(tmp);
            if req.enable_nfo {
                let _ = fs::remove_file(&nfo);
            }
            let recovered = if same_name { true } else { safe_move(&target, source).is_ok() };
            return Err(format!(
                "SRT 提交失败：{e}；视频恢复：{}",
                if recovered { "成功" } else { "失败，请手工检查残留文件" }
            ));
        }
    let target_string = target.to_string_lossy().into_owned();
    if !same_name {
        let target_identity = identity(&target)?;
        let nfo_string = req.enable_nfo.then(|| nfo.to_string_lossy().into_owned());
        let srt_string = if has_subtitle {
            identity(&srt).ok().map(|id| (srt.to_string_lossy().into_owned(), id))
        } else {
            None
        };
        if let Ok(mut map) = undo_store().lock() {
            map.insert(
                req.id.clone(),
                UndoRecord {
                    original: req.path.clone(),
                    target: target_string.clone(),
                    expected: target_identity,
                    nfo: nfo_string,
                    srt: srt_string,
                },
            );
        }
    }
    Ok(json!({
        "id": req.id,
        "outputPath": target_string,
        "renamed": !same_name,
        "nfoPath": req.enable_nfo.then(|| nfo.to_string_lossy().into_owned()),
        "srtPath": has_subtitle.then(|| srt.to_string_lossy().into_owned()),
    }))
}

pub fn undo(id: &str) -> Result<Value, String> {
    let record = undo_store()
        .lock()
        .map_err(|e| e.to_string())?
        .get(id)
        .cloned()
        .ok_or("仅能撤销本次应用内已提交的改名")?;
    let original = Path::new(&record.original);
    if original.exists() {
        return Err("原路径已占用，拒绝覆盖".into());
    }
    match identity(Path::new(&record.target)) {
        Ok(actual) if actual == record.expected => {}
        Ok(_) => return Err("目标文件已被修改，拒绝撤销".into()),
        Err(_) => return Err("目标文件不存在，无法撤销".into()),
    }
    safe_move(Path::new(&record.target), original)?;
    let mut warnings = Vec::new();
    if let Some(nfo) = &record.nfo
        && fs::remove_file(nfo).is_err() {
            warnings.push(format!("视频已恢复，但 NFO 清理失败：{nfo}"));
        }
    if let Some((srt, expected)) = &record.srt {
        match identity(Path::new(srt)) {
            Ok(actual) if actual == *expected => {
                if fs::remove_file(srt).is_err() {
                    warnings.push("视频已恢复，但 SRT 清理失败，请手工检查".into());
                }
            }
            _ => warnings.push("SRT 已被修改或移走，撤销时未删除".into()),
        }
    }
    if let Ok(mut map) = undo_store().lock() {
        map.remove(id);
    }
    Ok(json!({ "id": id, "filePath": record.original, "restored": true, "warnings": warnings }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::{MediaInfo, Suggestion};

    fn sample_req(dir: &Path, enable_srt: bool, id: &str) -> RenameRequest {
        let path = dir.join("clip.mp4");
        fs::write(&path, b"video-bytes").unwrap();
        RenameRequest {
            id: id.into(),
            path: path.to_string_lossy().into_owned(),
            file_name: "clip.mp4".into(),
            duration: 125.0,
            media: Some(MediaInfo { video_codec: "h264".into(), width: 1920, height: 1080, framerate: "30.000".into(), aspect: "16:9".into(), ..Default::default() }),
            suggestion: Suggestion {
                title: "测试-标题".into(),
                plot: "剧情 & <描述>".into(),
                tags: vec!["标签".into()],
                proposed_name: "20260101-1200_测试-标题_AI_RENAMED".into(),
            },
            subtitle: enable_srt.then(|| "1\n00:00:00,000 --> 00:00:01,000\n你好\n".to_string()),
            enable_nfo: true,
            enable_srt,
        }
    }

    #[test]
    fn approve_renames_and_writes_nfo_srt_then_undo_restores() {
        let dir = tempfile::tempdir().unwrap();
        let req = sample_req(dir.path(), true, "test-a");
        let out = approve(&req).unwrap();
        let target = PathBuf::from(out["outputPath"].as_str().unwrap());
        assert!(target.is_file());
        assert!(!Path::new(&req.path).exists());
        assert!(target.with_extension("nfo").is_file());
        assert!(target.with_extension("srt").is_file());
        let nfo = fs::read_to_string(target.with_extension("nfo")).unwrap();
        assert!(nfo.contains("剧情 &amp; &lt;描述&gt;"));
        let undone = undo("test-a").unwrap();
        assert_eq!(undone["restored"], true);
        assert!(Path::new(&req.path).is_file());
        assert!(!target.exists());
        assert!(!target.with_extension("nfo").exists());
        assert!(!target.with_extension("srt").exists());
    }

    #[test]
    fn conflict_gets_numbered_suffix_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let req = sample_req(dir.path(), false, "test-b");
        let existing = dir.path().join("20260101-1200_测试-标题_AI_RENAMED.mp4");
        fs::write(&existing, b"other-video").unwrap();
        let out = approve(&req).unwrap();
        assert!(out["outputPath"].as_str().unwrap().contains("_1.mp4"));
        assert_eq!(fs::read(&existing).unwrap(), b"other-video");
    }

    #[test]
    fn undo_refuses_when_target_was_modified() {
        let dir = tempfile::tempdir().unwrap();
        let req = sample_req(dir.path(), false, "test-c");
        let out = approve(&req).unwrap();
        let target = PathBuf::from(out["outputPath"].as_str().unwrap());
        fs::write(&target, b"changed-after").unwrap();
        let err = undo("test-c").unwrap_err();
        assert!(err.contains("已被修改"));
        assert!(target.is_file());
    }
}

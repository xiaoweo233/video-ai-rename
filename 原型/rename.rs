use crate::types::*;
use std::fs;
use std::path::Path;

use tauri::{ Emitter, State };

use crate::state::*;
use crate::dependencies::*;
use crate::queue::*;
use crate::ai::*;
use crate::pipeline::*;

pub(crate) fn win_error_message(code: u32) -> &'static str {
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

// 只做一次原始 MoveFileExW(flags=0)：目标存在则失败、绝不覆盖。
#[cfg(windows)]
pub(crate) fn move_exact(from: &Path, to: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" {
        fn MoveFileExW(a: *const u16, b: *const u16, flags: u32) -> i32;
        fn GetLastError() -> u32;
    }
    let a = from
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let b = to
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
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

// 暂存放到 EXE 同目录 vair-app/temp（与目标同卷更利于改名）；目录不可用时才退回系统临时目录。
pub(crate) fn staging_tmp_path() -> std::path::PathBuf {
    let dir = match app_dir() {
        Ok(base) => {
            let d = base.join("temp");
            if fs::create_dir_all(&d).is_ok() {
                d
            } else {
                std::env::temp_dir()
            }
        }
        Err(_) => std::env::temp_dir(),
    };
    dir.join(format!(".vair-{}.tmp", unique_id()))
}

// 把 io::Error 翻成带中文含义与错误码的提示，便于定位真实的 Windows 失败原因。
pub(crate) fn io_error_hint(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => format!("{}（错误码 {code}）", win_error_message(code as u32)),
        None => e.to_string(),
    }
}

// 回退方案：复制到目标（create_new 不覆盖）再删除源。用于 rename 被拒绝但读写可行的场景
// （如只读/占位/ACL 边界）。失败时回滚已建的目标文件。
#[cfg(windows)]
pub(crate) fn copy_then_delete(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err("目标文件已存在".into());
    }
    let mut src =
        fs::File::open(from).map_err(|e| format!("读取源文件失败：{}（{}）", io_error_hint(&e), from.display()))?;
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
pub(crate) fn safe_move(from: &Path, to: &Path) -> Result<(), String> {
    // 只读属性会让部分环境下改名被拒，先尽量清除。
    if let Ok(meta) = fs::metadata(from) {
        if meta.permissions().readonly() {
            let mut p = meta.permissions();
            p.set_readonly(false);
            let _ = fs::set_permissions(from, p);
        }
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
pub(crate) fn safe_move(from: &Path, to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err("目标文件已存在".into());
    }
    fs::hard_link(from, to).map_err(|e| e.to_string())?;
    if let Err(e) = fs::remove_file(from) {
        let _ = fs::remove_file(to);
        return Err(e.to_string());
    }
    Ok(())
}

pub(crate) fn xml_escape(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(*c,'\u{0}'..='\u{8}'|'\u{b}'|'\u{c}'|'\u{e}'..='\u{1f}'))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(crate) fn fraction_to_decimal(s: &str) -> String {
    if let Some((n, d)) = s.split_once('/') {
        if let (Ok(n), Ok(d)) = (n.parse::<f64>(), d.parse::<f64>()) {
            if d != 0.0 {
                return format!("{:.3}", n / d);
            }
        }
    }
    s.parse::<f64>()
        .map(|v| format!("{:.3}", v))
        .unwrap_or_else(|_| "0.000".into())
}

pub(crate) fn kbps(s: &str) -> String {
    s.parse::<f64>()
        .map(|v| format!("{}", (v / 1000.0).round() as i64))
        .unwrap_or_else(|_| "0".into())
}

pub(crate) fn aspect_ratio(width: u32, height: u32) -> String {
    fn gcd(a: u32, b: u32) -> u32 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    if width == 0 || height == 0 {
        return "0:0".into();
    }
    let g = gcd(width, height);
    format!("{}:{}", width / g, height / g)
}

pub(crate) fn h264_profile(p: &str) -> String {
    match p.trim() {
        "Constrained Baseline" | "Baseline" => "66".into(),
        "Main" => "77".into(),
        "Extended" => "88".into(),
        "High" => "100".into(),
        "High 10" => "110".into(),
        "High 4:2:2" => "122".into(),
        "High 4:4:4 Predictive" | "High 4:4:4" => "244".into(),
        other => other.to_string(),
    }
}

pub(crate) fn scan_type(order: &str) -> String {
    match order.trim() {
        "" | "progressive" | "unknown" => "Progressive".into(),
        "tt" | "bb" | "tb" | "bt" => "Interlaced".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "Progressive".into(),
            }
        }
    }
}

pub(crate) fn probe_media(data: &serde_json::Value, duration: f64) -> MediaInfo {
    let mut m = MediaInfo::default();
    let streams = data
        .get("streams")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut have_video = false;
    let mut have_audio = false;
    for st in &streams {
        let codec_type = st.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
        if codec_type == "video" && !have_video {
            have_video = true;
            m.video_codec = st
                .get("codec_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            m.width = st.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            m.height = st.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let rate = st
                .get("avg_frame_rate")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && *s != "0/0")
                .or_else(|| st.get("r_frame_rate").and_then(|v| v.as_str()))
                .unwrap_or("0");
            m.framerate = fraction_to_decimal(rate);
            m.video_bitrate = kbps(st.get("bit_rate").and_then(|v| v.as_str()).unwrap_or("0"));
            m.pix_fmt = st
                .get("pix_fmt")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let profile = st.get("profile").and_then(|v| v.as_str()).unwrap_or("");
            m.profile = if m.video_codec.eq_ignore_ascii_case("h264") {
                h264_profile(profile)
            } else {
                profile.to_string()
            };
            m.video_duration = st
                .get("duration")
                .and_then(|v| v.as_str())
                .and_then(|v| v.parse().ok())
                .unwrap_or(duration);
            m.aspect = aspect_ratio(m.width, m.height);
            m.color_space = st
                .get("color_space")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            m.color_range = st
                .get("color_range")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            m.color_transfer = st
                .get("color_transfer")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            m.color_primaries = st
                .get("color_primaries")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            m.level = st
                .get("level")
                .and_then(|v| v.as_i64())
                .map(|v| v.to_string())
                .unwrap_or_default();
            m.scan_type = scan_type(st.get("field_order").and_then(|v| v.as_str()).unwrap_or(""));
        } else if codec_type == "audio" && !have_audio {
            have_audio = true;
            m.audio_codec = st
                .get("codec_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            m.audio_channels = st.get("channels").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            m.sample_rate = st
                .get("sample_rate")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            m.channel_layout = st
                .get("channel_layout")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            m.audio_language = st
                .get("tags")
                .and_then(|t| t.get("language"))
                .and_then(|v| v.as_str())
                .unwrap_or("und")
                .to_string();
            m.audio_bitrate = kbps(st.get("bit_rate").and_then(|v| v.as_str()).unwrap_or("0"));
        }
    }
    m
}

pub(crate) fn build_nfo(item: &QueueItem, suggestion: &Suggestion) -> String {
    let runtime = (item.duration / 60.0) as u64;
    let processed_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| format!("{:.3}", d.as_secs_f64()))
        .unwrap_or_else(|_| "0.000".into());
    let mut s = String::new();
    s.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    s.push_str("<movie>\n");
    s.push_str(&format!(
        "    <title>{}</title>\n",
        xml_escape(&suggestion.title)
    ));
    s.push_str(&format!(
        "    <plot>{}</plot>\n",
        xml_escape(&suggestion.plot)
    ));
    s.push_str(&format!("    <runtime>{}</runtime>\n", runtime));
    s.push_str(&format!(
        "    <originaltitle>{}</originaltitle>\n",
        xml_escape(&item.file_name)
    ));
    if let Some(m) = &item.media {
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
    s.push_str("    <hammy version=\"1\">\n");
    s.push_str("        <status>ok</status>\n");
    s.push_str(&format!(
        "        <processed_at>{}</processed_at>\n",
        processed_at
    ));
    s.push_str("        <thumb_time>00:00:00</thumb_time>\n");
    s.push_str("    </hammy>\n");
    s.push_str("</movie>\n");
    s
}

pub(crate) fn approve(app: &tauri::AppHandle, s: &Shared, id: &str) -> Result<QueueItem, String> {
    let _guard = s.commit.lock().unwrap();
    let (item, original, c) = {
        let g = s.inner.lock().unwrap();
        let item = g
            .items
            .iter()
            .find(|i| i.id == id)
            .ok_or("条目不存在")?
            .clone();
        let original = g.ids.get(id).ok_or("缺少源文件身份")?.clone();
        (item, original, g.settings.clone())
    };
    if item.status != "pendingApproval" || item.preview {
        return Err("预览结果或非待审批条目不能提交".into());
    }
    let suggestion = item.suggestion.as_ref().ok_or("缺少建议")?;
    let source = Path::new(&item.path);
    if !same(&original, &identity(source)?) {
        return Err("源文件已被修改，请重新导入".into());
    }
    let stem = clean(&suggestion.proposed_name, 180);
    if stem.is_empty() {
        return Err("建议文件名无效".into());
    }
    let ext = source.extension().ok_or("视频扩展名丢失")?;
    let mut target = source.with_file_name(format!("{}.{}", stem, ext.to_string_lossy()));
    // 允许「审批名 == 原名」：不报错，直接按原名落盘（跳过更名这一步）。
    let same_name = target == source;
    let mut num = 1;
    let subtitle = c
        .enable_srt
        .then(|| {
            s.inner
                .lock()
                .unwrap()
                .subtitles
                .get(id)
                .filter(|(run, _)| Some(run.as_str()) == item.run_id.as_deref())
                .map(|(_, text)| text.clone())
        })
        .flatten();
    if !same_name {
        while target.exists()
            || (target.with_extension("nfo").exists() && c.enable_nfo)
            || (target.with_extension("srt").exists() && subtitle.is_some())
        {
            target = source.with_file_name(format!("{}_{}.{}", stem, num, ext.to_string_lossy()));
            num += 1;
            if num > 10000 {
                return Err("目标文件名冲突过多".into());
            }
        }
    }
    let nfo = target.with_extension("nfo");
    let srt = target.with_extension("srt");
    // 同名时视频不再更名，但 NFO/SRT 要覆盖旧文件（safe_move 不覆盖已存在目标）。
    if same_name {
        if c.enable_nfo {
            let _ = fs::remove_file(&nfo);
        }
        if subtitle.is_some() {
            let _ = fs::remove_file(&srt);
        }
    }
    let has_subtitle = subtitle.is_some();
    let mut staged_srt = None;
    if let Some(text) = subtitle {
        // 暂存放在系统临时目录（必然可写），不再写入用户媒体目录；
        // 提交时再移动到最终 .srt，跨卷由 safe_move 的 copy_then_delete 处理。
        let tmp = staging_tmp_path();
        fs::write(&tmp, text)
            .map_err(|e| format!("字幕暂存失败：{}（临时文件 {}）", io_error_hint(&e), tmp.display()))?;
        staged_srt = Some(tmp);
    }
    let mut staged = None;
    if c.enable_nfo {
        let tmp = staging_tmp_path();
        let content = build_nfo(&item, suggestion);
        if let Err(e) = fs::write(&tmp, content) {
            if let Some(p) = &staged_srt {
                let _ = fs::remove_file(p);
            }
            return Err(format!("NFO 暂存失败：{}（临时文件 {}）", io_error_hint(&e), tmp.display()));
        }
        staged = Some(tmp)
    }
    if !same_name {
        if let Err(e) = safe_move(source, &target) {
            if let Some(tmp) = staged {
                let _ = fs::remove_file(tmp);
            }
            if let Some(tmp) = staged_srt {
                let _ = fs::remove_file(tmp);
            }
            return Err(e);
        }
    }
    if let Some(tmp) = staged {
        if let Err(e) = safe_move(&tmp, &nfo) {
            let recovery = safe_move(&target, source);
            if let Some(p) = &staged_srt {
                let _ = fs::remove_file(p);
            }
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "NFO 提交失败：{e}；视频恢复：{}",
                if recovery.is_ok() {
                    "成功"
                } else {
                    "失败，请手工检查残留文件"
                }
            ));
        }
    }
    if let Some(tmp) = staged_srt {
        if let Err(e) = safe_move(&tmp, &srt) {
            let _ = fs::remove_file(&tmp);
            if c.enable_nfo {
                let _ = fs::remove_file(&nfo);
            }
            let recovered = safe_move(&target, source).is_ok();
            return Err(format!(
                "SRT 提交失败：{e}；视频恢复：{}",
                if recovered {
                    "成功"
                } else {
                    "失败，请手工检查残留文件"
                }
            ));
        }
    }
    let target_identity = identity(&target)?;
    let target_string = target.to_string_lossy().into_owned();
    let nfo_string = c.enable_nfo.then(|| nfo.to_string_lossy().into_owned());
    let srt_string = if has_subtitle {
        Some((srt.to_string_lossy().into_owned(), identity(&srt)?))
    } else {
        None
    };
    let out = {
        let mut g = s.inner.lock().unwrap();
        if !same_name {
            g.undo.insert(
                id.into(),
                (
                    item.path.clone(),
                    target_string.clone(),
                    target_identity,
                    nfo_string,
                    srt_string,
                ),
            );
        }
        g.subtitles.remove(id);
        let i = g.items.iter_mut().find(|i| i.id == id).unwrap();
        i.status = "renamed".into();
        i.stage = "completed".into();
        i.output_path = Some(target_string);
        i.clone()
    };
    let _ = app.emit("queue-updated", &out);
    log(
        app,
        s,
        "INFO",
        &format!(
            "审批通过并更名：{} → {}",
            out.file_name,
            out.output_path.as_deref().unwrap_or("")
        ),
        Some(id),
    );
    Ok(out)
}

#[tauri::command]
pub(crate) fn approve_item(
    app: tauri::AppHandle,
    s: State<'_, Shared>,
    id: String,
) -> Result<QueueItem, String> {
    approve(&app, &s, &id)
}

#[tauri::command]
pub(crate) fn approve_batch(
    app: tauri::AppHandle,
    s: State<'_, Shared>,
    ids: Vec<String>,
) -> Result<Vec<QueueItem>, String> {
    let mut out = Vec::new();
    for id in ids {
        out.push(approve(&app, &s, &id)?)
    }
    Ok(out)
}

#[tauri::command]
pub(crate) fn ignore_item(
    app: tauri::AppHandle,
    s: State<'_, Shared>,
    id: String,
) -> Result<QueueItem, String> {
    let out = {
        let mut g = s.inner.lock().unwrap();
        let i = g
            .items
            .iter_mut()
            .find(|i| i.id == id && i.status == "pendingApproval")
            .ok_or("条目不在待审批状态")?;
        i.status = "ignored".into();
        i.clone()
    };
    let _ = app.emit("queue-updated", &out);
    log(
        &app,
        s.inner(),
        "INFO",
        &format!("忽略建议：{}", out.file_name),
        Some(&id),
    );
    Ok(out)
}

#[tauri::command]
pub(crate) fn undo_item(app: tauri::AppHandle, s: State<'_, Shared>, id: String) -> Result<QueueItem, String> {
    let _lock = s.commit.lock().unwrap();
    let (original, target, expected, nfo, srt) = {
        let g = s.inner.lock().unwrap();
        g.undo
            .get(&id)
            .ok_or("仅能撤销本次应用内已提交的改名")?
            .clone()
    };
    if Path::new(&original).exists() {
        return Err("原路径已占用，拒绝覆盖".into());
    }
    if !same(&identity(Path::new(&target))?, &expected) {
        return Err("目标文件已被修改，拒绝撤销".into());
    }
    safe_move(Path::new(&target), Path::new(&original))?;
    if let Some(nfo) = nfo {
        if let Err(e) = fs::remove_file(&nfo) {
            log(
                &app,
                &s,
                "WARN",
                &format!("视频已恢复，但 NFO 清理失败：{e}"),
                Some(&id),
            );
        }
    }
    if let Some((srt, expected_srt)) = srt {
        if identity(Path::new(&srt))
            .map(|actual| same(&actual, &expected_srt))
            .unwrap_or(false)
        {
            if fs::remove_file(&srt).is_err() {
                log(
                    &app,
                    &s,
                    "WARN",
                    "视频已恢复，但 SRT 清理失败，请手工检查",
                    Some(&id),
                );
            }
        } else {
            log(
                &app,
                &s,
                "WARN",
                "SRT 已被修改或移走，撤销时未删除",
                Some(&id),
            );
        }
    }
    let out = {
        let mut g = s.inner.lock().unwrap();
        g.undo.remove(&id);
        g.ids.insert(id.clone(), identity(Path::new(&original))?);
        let i = g.items.iter_mut().find(|i| i.id == id).unwrap();
        i.status = "queued".into();
        i.stage = "queued".into();
        i.suggestion = None;
        i.output_path = None;
        i.progress = 0;
        i.clone()
    };
    let _ = app.emit("queue-updated", &out);
    log(
        &app,
        s.inner(),
        "INFO",
        &format!("撤销更名：{}", out.file_name),
        Some(&id),
    );
    Ok(out)
}

#[tauri::command]
pub(crate) async fn get_thumbnail(
    app: tauri::AppHandle,
    s: State<'_, Shared>,
    id: String,
) -> Result<String, String> {
    let (path, thumbnail, c) = {
        let g = s.inner.lock().unwrap();
        let i = g.items.iter().find(|i| i.id == id).ok_or("条目不存在")?;
        (i.path.clone(), i.thumbnail.clone(), g.settings.clone())
    };
    if let Some(t) = thumbnail {
        return Ok(t);
    }
    let ffmpeg = dependencies(&app, &c).ffmpeg.ok_or("找不到 ffmpeg")?;
    let flag = std::sync::atomic::AtomicBool::new(false);
    let data = frame(&ffmpeg, &path, 0.0, c.frame_max_side, &flag).await?;
    update(&app, &s, &id, |i| i.thumbnail = Some(data.clone()));
    Ok(data)
}

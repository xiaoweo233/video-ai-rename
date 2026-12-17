use crate::types::*;
use std::fs;
use std::path::Path;
use std::time::Duration;

use tauri::State;

use crate::state::*;
use crate::config::*;
use crate::transcribe::*;

#[tauri::command]
pub(crate) async fn test_connection(s: State<'_, Shared>) -> Result<String, String> {
    let c = s.inner.lock().unwrap().settings.clone();
    validated(&c)?;
    let url = format!("{}/models", c.base_url.trim_end_matches('/'));
    let r = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?
        .get(url)
        .bearer_auth(&c.api_key)
        .send()
        .await
        .map_err(|e| format!("连接失败：{e}"))?;
    if !r.status().is_success() {
        return Err(format!(
            "服务返回 HTTP {}，请检查地址、密钥与模型",
            r.status()
        ));
    }
    Ok("连接成功".into())
}

#[tauri::command]
pub(crate) async fn list_models(base_url: String, api_key: String) -> Result<Vec<String>, String> {
    let url = reqwest::Url::parse(&base_url).map_err(|_| "请输入有效的 API 地址")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("API 地址必须使用 http:// 或 https://".into());
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("API 地址不应包含账号、查询参数或片段".into());
    }
    let endpoint = format!("{}/models", base_url.trim_end_matches('/'));
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.get(endpoint);
    if !api_key.trim().is_empty() {
        request = request.bearer_auth(&api_key);
    }
    let response = request
        .send()
        .await
        .map_err(|e| format!("连接模型服务失败：{e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "获取模型列表失败：HTTP {}，请检查地址和密钥",
            response.status()
        ));
    }
    let payload: serde_json::Value = response
        .json()
        .await
        .map_err(|_| "模型服务返回的数据不是 JSON")?;
    let models = payload
        .get("data")
        .and_then(|value| value.as_array())
        .ok_or("模型服务未返回 data 列表")?;
    let mut ids: Vec<String> = models
        .iter()
        .filter_map(|model| model.get("id").and_then(|id| id.as_str()))
        .filter(|id| !id.trim().is_empty())
        .map(str::to_owned)
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

pub(crate) fn message_parts(v: &serde_json::Value) -> (String, String, String) {
    let message = v.pointer("/choices/0/message");
    let content = message
        .and_then(|m| m.get("content"))
        .map(text_of)
        .unwrap_or_default();
    let reasoning = message
        .and_then(|m| m.get("reasoning_content"))
        .map(text_of)
        .unwrap_or_default();
    let finish = v
        .pointer("/choices/0/finish_reason")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    (content, reasoning, finish)
}

// Message content may be a plain string or an array of typed parts.
pub(crate) fn text_of(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(items) => items
            .iter()
            .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

// Find the matching close brace for a JSON object, ignoring braces inside strings.
pub(crate) fn balanced_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, &byte) in bytes.iter().enumerate().skip(start) {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

// Drop commas that directly precede a closing brace/bracket (common model slip).
pub(crate) fn repair_trailing_commas(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (index, &ch) in chars.iter().enumerate() {
        if ch == ',' {
            let rest = chars[index + 1..]
                .iter()
                .skip_while(|c| c.is_whitespace())
                .next();
            if matches!(rest, Some('}') | Some(']')) {
                continue;
            }
        }
        out.push(ch);
    }
    out
}

pub(crate) fn parse_loose_json(text: &str) -> Option<serde_json::Value> {
    let cleaned: String = text
        .replace('\u{feff}', "")
        .replace("```json", "```")
        .replace("```JSON", "```");
    let bytes = cleaned.as_bytes();
    let try_at = |slice: &str| {
        serde_json::from_str::<serde_json::Value>(slice)
            .ok()
            .or_else(|| {
                serde_json::from_str::<serde_json::Value>(&repair_trailing_commas(slice)).ok()
            })
    };
    for (index, &byte) in bytes.iter().enumerate() {
        if byte != b'{' {
            continue;
        }
        if let Some(end) = balanced_end(bytes, index) {
            if let Some(value) = try_at(&cleaned[index..=end]) {
                if value.is_object() {
                    return Some(value);
                }
            }
        }
    }
    // Last resort: broad first..last brace span.
    cleaned
        .find('{')
        .and_then(|start| cleaned.rfind('}').map(|end| (start, end)))
        .and_then(|(start, end)| try_at(&cleaned[start..=end]))
}

pub(crate) async fn analyze(
    c: &Settings,
    path: &str,
    duration: f64,
    transcript: Option<&str>,
    frames: &[String],
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(String, String, Vec<String>), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(c.ai_timeout))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("{}/chat/completions", c.base_url.trim_end_matches('/'));
    let speech = transcript
        .map(|value| {
            let text = value
                .lines()
                .filter(|line| {
                    !line.trim().is_empty()
                        && !line.contains(" --> ")
                        && !line.trim().chars().all(|ch| ch.is_ascii_digit())
                })
                .collect::<Vec<_>>()
                .join(" ");
            format!(
                "\n[语音转写参考] {}",
                text.chars().take(1200).collect::<String>()
            )
        })
        .unwrap_or_default();
    let mut content = vec![
        serde_json::json!({"type":"text","text":format!("{}\n{}",c.prompt,aux_reference(&Path::new(path).file_name().unwrap_or_default().to_string_lossy(),duration,&speech))}),
    ];
    for image in frames {
        content.push(serde_json::json!({"type":"image_url","image_url":{"url":image}}))
    }
    let body = serde_json::json!({"model":c.model,"messages":[{"role":"system","content":c.system_prompt},{"role":"user","content":content}],"max_tokens":4096,"temperature":0.2});
    let mut last = "AI 请求失败".to_string();
    for attempt in 0..=c.retry_times {
        cancelled(cancel)?;
        let response = tokio::select! {x=client.post(&url).bearer_auth(&c.api_key).json(&body).send()=>x,_=async{loop{if cancel.load(std::sync::atomic::Ordering::Relaxed){break}tokio::time::sleep(Duration::from_millis(100)).await}}=>return Err("已取消".into())};
        match response {
            Ok(r) => {
                let status = r.status();
                if status.is_success() {
                    let v: serde_json::Value = r.json().await.map_err(|_| "服务响应不是 JSON")?;
                    let (content, reasoning, finish) = message_parts(&v);
                    // 推理模型（如 WeMM / Qwen 系列）会先输出 reasoning_content，
                    // 若正式内容为空则回退到推理内容中提取 JSON。
                    let candidate: &str = if content.trim().is_empty() {
                        &reasoning
                    } else {
                        &content
                    };
                    let parsed =
                        parse_loose_json(candidate).or_else(|| parse_loose_json(&reasoning));
                    if let Some(v) = parsed {
                        if let Some(title) = v.get("title").and_then(|x| x.as_str()) {
                            let title = clean(title, 50);
                            if !title.is_empty() {
                                let plot = v
                                    .get("plot")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("")
                                    .to_owned();
                                let tags = v
                                    .get("tags")
                                    .and_then(|x| x.as_array())
                                    .map(|a| {
                                        a.iter()
                                            .filter_map(|x| x.as_str().map(str::to_owned))
                                            .take(20)
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                return Ok((title, plot, tags));
                            }
                        }
                        last = format!(
                            "AI 返回的 JSON 缺少有效 title（finish={finish}）：{}",
                            candidate.chars().take(200).collect::<String>()
                        );
                    } else {
                        last = if content.trim().is_empty() && finish == "length" {
                            "AI 在生成结果前被截断（推理过长），请增大最大输出或关闭思考模式".into()
                        } else if candidate.trim().is_empty() {
                            format!("AI 未返回有效内容（finish={finish}）")
                        } else {
                            format!(
                                "AI 返回的 title 或 JSON 无效（finish={finish}）：{}",
                                candidate.chars().take(300).collect::<String>()
                            )
                        };
                    }
                } else {
                    last = format!("AI 服务返回 HTTP {status}；请检查密钥、地址及模型");
                    if !status.is_server_error() && status.as_u16() != 429 {
                        return Err(last);
                    }
                }
            }
            Err(_) => last = "无法连接 AI 服务或请求超时".into(),
        }
        if attempt < c.retry_times {
            tokio::select! {_=tokio::time::sleep(Duration::from_secs((attempt+1) as u64))=>{},_=async{loop{if cancel.load(std::sync::atomic::Ordering::Relaxed){break}tokio::time::sleep(Duration::from_millis(100)).await}}=>return Err("已取消".into())}
        }
    }
    Err(last)
}

pub(crate) fn clean(input: &str, max: usize) -> String {
    let mut s = String::new();
    for c in input.trim().chars().take(max) {
        if c.is_control() || "<>:\"/\\|?*".contains(c) || c.is_whitespace() {
            s.push('_')
        } else {
            s.push(c)
        }
    }
    let s = s.trim_matches(|c| " ._-".contains(c)).to_string();
    if matches!(
        s.split('_')
            .next()
            .unwrap_or("")
            .split('.')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase()
            .as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        format!("{s}_")
    } else {
        s
    }
}

// 判断文件名（不含扩展名的 stem）是否含「处理标记」：按 _ 边界、忽略大小写。
// 兼容标记自身带下划线（默认 AI_RENAMED），避免按 '_' 拆段永远匹配不到。
pub(crate) fn has_marker(stem: &str, marker: &str) -> bool {
    let m = clean(marker, 30); // 与 proposed() 写入文件名时的归一化保持一致
    if m.is_empty() {
        return false;
    }
    let hay = format!("_{}_", stem.to_lowercase());
    let needle = format!("_{}_", m.to_lowercase());
    hay.contains(&needle)
}

// 拼接给 AI 的「辅助参考信息」：原始文件名 + 视频时长（+ 可选语音转写参考）。
pub(crate) fn aux_reference(file_name: &str, duration: f64, speech: &str) -> String {
    format!(
        "[辅助参考信息] 原始文件名: {}，时长: {:.1} 秒{}",
        file_name, duration, speech
    )
}

pub(crate) fn proposed(c: &Settings, path: &str, creation: &str, title: &str) -> String {
    let p = Path::new(path);
    let mut parts = Vec::new();
    if c.include_date {
        let date = chrono::DateTime::parse_from_rfc3339(creation)
            .ok()
            .map(|d| d.format("%Y%m%d-%H%M").to_string())
            .or_else(|| {
                fs::metadata(p).ok()?.modified().ok().map(|t| {
                    let d: chrono::DateTime<chrono::Local> = t.into();
                    d.format("%Y%m%d-%H%M").to_string()
                })
            })
            .unwrap_or_default();
        if !date.is_empty() {
            parts.push(date)
        }
    }
    parts.push(clean(title, 50));
    if c.enable_marker && !c.processed_marker.is_empty() {
        parts.push(clean(&c.processed_marker, 30))
    }
    if c.include_original {
        parts.push(clean(
            &p.file_stem().unwrap_or_default().to_string_lossy(),
            30,
        ))
    }
    parts
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

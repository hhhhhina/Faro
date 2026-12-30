use std::time::Duration;

use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ureq::tls::{TlsConfig, TlsProvider};
use ureq::Agent;
use url::Url;

use crate::db::DidaDb;
use crate::error::{DidaError, Result};
use crate::memory::{infer_resistance_level, split_dump_segments};
use crate::models::{Priority, ResistanceLevel, Task};
use crate::nlp::parse_quick_capture;
use crate::recurrence::parse_date_strict;
use crate::repo::TaskRepo;

pub const AI_PROVIDER_CONFIG_META_KEY: &str = "ai_provider_config";
const AI_HTTP_TIMEOUT: Duration = Duration::from_secs(25);
const AI_MAX_RESPONSE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderPreset {
    #[default]
    Deepseek,
    Siliconflow,
    Ollama,
    Custom,
}

impl AiProviderPreset {
    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::Deepseek => "https://api.deepseek.com/v1",
            Self::Siliconflow => "https://api.siliconflow.cn/v1",
            Self::Ollama => "http://127.0.0.1:11434/v1",
            Self::Custom => "",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::Deepseek => "deepseek-chat",
            Self::Siliconflow => "Qwen/Qwen2.5-7B-Instruct",
            Self::Ollama => "qwen2.5:7b",
            Self::Custom => "",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiProviderConfig {
    pub enabled: bool,
    pub preset: AiProviderPreset,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

impl Default for AiProviderConfig {
    fn default() -> Self {
        let preset = AiProviderPreset::Deepseek;
        Self {
            enabled: false,
            preset,
            base_url: preset.default_base_url().to_string(),
            model: preset.default_model().to_string(),
            api_key: String::new(),
        }
    }
}

impl std::fmt::Debug for AiProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiProviderConfig")
            .field("enabled", &self.enabled)
            .field("preset", &self.preset)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiProviderPublicConfig {
    pub enabled: bool,
    pub preset: AiProviderPreset,
    pub base_url: String,
    pub model: String,
    pub has_api_key: bool,
}

impl AiProviderConfig {
    pub fn to_public(&self) -> AiProviderPublicConfig {
        AiProviderPublicConfig {
            enabled: self.enabled,
            preset: self.preset,
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            has_api_key: !self.api_key.trim().is_empty(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiScoutResult {
    pub micro_step_0: String,
    pub prep_draft_md: String,
    pub suggested_resistance: ResistanceLevel,
    pub used_ai: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiDumpCandidate {
    pub title: String,
    pub resistance_level: ResistanceLevel,
    pub start_date: Option<String>,
    pub tags: Vec<String>,
    pub micro_step_0: Option<String>,
}

pub struct AiProviderRepo;

impl AiProviderRepo {
    pub fn load(db: &DidaDb) -> Result<AiProviderConfig> {
        let raw: Option<String> = db
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1 AND deleted_at IS NULL",
                [AI_PROVIDER_CONFIG_META_KEY],
                |r| r.get(0),
            )
            .optional()?;
        match raw {
            Some(s) => serde_json::from_str::<AiProviderConfig>(&s).map_err(|e| {
                DidaError::Validation(format!(
                    "corrupt {AI_PROVIDER_CONFIG_META_KEY} metadata: {e}"
                ))
            }),
            None => Ok(AiProviderConfig::default()),
        }
    }

    pub fn load_public(db: &DidaDb) -> Result<AiProviderPublicConfig> {
        Ok(Self::load(db)?.to_public())
    }

    pub fn save(db: &DidaDb, config: &AiProviderConfig) -> Result<AiProviderPublicConfig> {
        let normalized = normalize_and_validate_config(config)?;
        let serialized = serde_json::to_string(&normalized).map_err(|e| {
            DidaError::Validation(format!("failed to serialize ai_provider_config: {e}"))
        })?;
        let now = Utc::now().timestamp_millis();

        // Device-local only: NEVER emit sync_ops or advance HLC.
        db.with_immediate_tx(|tx| {
            tx.execute(
                "INSERT INTO app_meta (key, value, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?3, NULL)
                 ON CONFLICT(key) DO UPDATE SET
                     value = excluded.value,
                     updated_at = excluded.updated_at,
                     deleted_at = NULL",
                params![AI_PROVIDER_CONFIG_META_KEY, serialized, now],
            )?;
            Ok(())
        })?;
        Ok(normalized.to_public())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_partial(
        db: &DidaDb,
        enabled: Option<bool>,
        preset: Option<AiProviderPreset>,
        base_url: Option<String>,
        model: Option<String>,
        api_key: Option<String>,
        clear_api_key: bool,
    ) -> Result<AiProviderPublicConfig> {
        if clear_api_key && api_key.is_some() {
            return Err(DidaError::Validation(
                "cannot pass both api_key and clear_api_key".into(),
            ));
        }
        let mut cfg = Self::load(db)?;
        if let Some(p) = preset {
            let changed_preset = cfg.preset != p;
            cfg.preset = p;
            if changed_preset && base_url.is_none() && !p.default_base_url().is_empty() {
                cfg.base_url = p.default_base_url().to_string();
            }
            if changed_preset && model.is_none() && !p.default_model().is_empty() {
                cfg.model = p.default_model().to_string();
            }
        }
        if let Some(en) = enabled {
            cfg.enabled = en;
        }
        if let Some(u) = base_url {
            cfg.base_url = u;
        }
        if let Some(m) = model {
            cfg.model = m;
        }
        if clear_api_key {
            cfg.api_key.clear();
        } else if let Some(k) = api_key {
            cfg.api_key = k;
        }
        Self::save(db, &cfg)
    }

    pub fn scout_task_offline(task: &Task) -> AiScoutResult {
        let inferred = infer_resistance_level(&format!("{} {}", task.title, task.notes_md));
        let suggested_resistance = if task.postpone_days >= 2 || task.priority == Priority::High {
            task.resistance_level.max(inferred).max(ResistanceLevel::L2)
        } else {
            task.resistance_level.max(inferred)
        };

        let micro_step_0 = match suggested_resistance {
            ResistanceLevel::L3 => {
                format!("只用 5 分钟：打开「{}」工作区，写下 3 行核心标题/问题，绝不追求完美", task.title)
            }
            ResistanceLevel::L2 => {
                format!("先做 2 分钟准备：打开「{}」所需资料并列出第一步清单", task.title)
            }
            ResistanceLevel::L1 => format!("直接花 2 分钟快速处理「{}」", task.title),
        };

        let notes_hint = if task.notes_md.trim().is_empty() {
            "（暂无补充备注，可先写下 1 句期望产出）".to_string()
        } else {
            let trimmed: String = task.notes_md.trim().chars().take(180).collect();
            trimmed
        };

        let prep_draft_md = format!(
            "## 「{title}」前 30% 启动草稿\n\n\
             ### 1. 本次最小完成定义（MVP）\n\
             - 只需推进到可交付初版即可，避免陷入细节完美主义。\n\n\
             ### 2. 现有线索\n\
             - {notes_hint}\n\n\
             ### 3. 破盾三步走\n\
             - [ ] 第 0 步（5 分钟）：{micro_step_0}\n\
             - [ ] 第 1 步（15 分钟）：填充核心内容骨架\n\
             - [ ] 第 2 步（5 分钟）：快速自检并收尾\n",
            title = task.title,
        );

        AiScoutResult {
            micro_step_0,
            prep_draft_md,
            suggested_resistance,
            used_ai: false,
        }
    }

    pub fn organize_dump_offline(
        raw_text: &str,
        now_ms: i64,
        tz: &str,
    ) -> Result<Vec<AiDumpCandidate>> {
        let segments = split_dump_segments(raw_text);
        if segments.is_empty() {
            return Err(DidaError::Validation(
                "brain dump text cannot be empty".into(),
            ));
        }
        let mut out = Vec::with_capacity(segments.len());
        for seg in segments {
            let (title, start_date, tags) = match parse_quick_capture(&seg, now_ms, tz) {
                Ok(draft) => (draft.title, draft.start_date, draft.tags),
                Err(_) => (seg.clone(), None, Vec::new()),
            };
            let resistance_level = infer_resistance_level(&title);
            let micro_step_0 = match resistance_level {
                ResistanceLevel::L3 => Some(format!("用 5 分钟写下「{title}」的 3 点初稿大纲")),
                ResistanceLevel::L2 => Some(format!("打开「{title}」相关文件并确认第一步")),
                ResistanceLevel::L1 => None,
            };
            out.push(AiDumpCandidate {
                title,
                resistance_level,
                start_date,
                tags,
                micro_step_0,
            });
        }
        Ok(out)
    }

    pub fn scout_task(db: &DidaDb, task_id: &str) -> Result<AiScoutResult> {
        let task = TaskRepo::get(db, task_id)?;
        let cfg = Self::load(db)?;
        if !cfg.enabled || cfg.base_url.trim().is_empty() || cfg.model.trim().is_empty() {
            return Ok(Self::scout_task_offline(&task));
        }

        let system_prompt = "你是抗拖延任务破冰助手。请针对用户任务输出严格 JSON 对象，不要附加解释：\
            {\"micro_step_0\":\"5分钟内可完成的纯机械破冰微动作\",\"prep_draft_md\":\"帮用户完成前30%的Markdown启动草稿\",\"suggested_resistance\":\"l1|l2|l3\"}";
        let user_prompt = format!(
            "任务标题：{}\n备注：{}\n当前抗拒度：{}\n跨日延期次数：{}\n标签：{}",
            task.title,
            task.notes_md,
            task.resistance_level.as_str(),
            task.postpone_days,
            task.tags.join(", ")
        );

        let content = call_openai_chat(&cfg, system_prompt, &user_prompt, 700)?;
        let parsed: Value = parse_json_from_llm(&content)?;

        let micro_step_0 = parsed
            .get("micro_step_0")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DidaError::Validation("AI scout response missing non-empty micro_step_0".into())
            })?
            .to_string();
        let prep_draft_md = parsed
            .get("prep_draft_md")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DidaError::Validation("AI scout response missing non-empty prep_draft_md".into())
            })?
            .to_string();
        let suggested_resistance = parsed
            .get("suggested_resistance")
            .and_then(Value::as_str)
            .and_then(|s| ResistanceLevel::parse(s).ok())
            .unwrap_or(task.resistance_level);

        Ok(AiScoutResult {
            micro_step_0,
            prep_draft_md,
            suggested_resistance,
            used_ai: true,
        })
    }

    pub fn organize_dump(
        db: &DidaDb,
        raw_text: &str,
        now_ms: i64,
        tz: &str,
    ) -> Result<(Vec<AiDumpCandidate>, bool)> {
        if raw_text.trim().is_empty() {
            return Err(DidaError::Validation(
                "brain dump text cannot be empty".into(),
            ));
        }
        let cfg = Self::load(db)?;
        if !cfg.enabled || cfg.base_url.trim().is_empty() || cfg.model.trim().is_empty() {
            return Ok((Self::organize_dump_offline(raw_text, now_ms, tz)?, false));
        }

        let system_prompt = "你是结构化待办整理器。请把用户的碎碎念拆解为严格 JSON 数组（不要包裹多余文字），每项包含：\
            {\"title\":\"简洁行动标题\",\"resistance_level\":\"l1|l2|l3\",\"start_date\":\"YYYY-MM-DD或null\",\"tags\":[\"标签\"],\"micro_step_0\":\"可选第0步或null\"}";
        let today = crate::planning::conflicts::ms_to_local_date(
            now_ms,
            crate::planning::conflicts::parse_tz(tz)?,
        );
        let user_prompt = format!("今天日期：{today}\n原始记录：\n{raw_text}");

        let content = call_openai_chat(&cfg, system_prompt, &user_prompt, 900)?;
        let parsed: Value = parse_json_from_llm(&content)?;
        let arr = parsed
            .as_array()
            .or_else(|| parsed.get("tasks").and_then(Value::as_array))
            .ok_or_else(|| {
                DidaError::Validation("AI organize_dump response must be a JSON array".into())
            })?;

        let mut candidates = Vec::new();
        for item in arr {
            let Some(title) = item
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let resistance_level = item
                .get("resistance_level")
                .and_then(Value::as_str)
                .and_then(|s| ResistanceLevel::parse(s).ok())
                .unwrap_or_else(|| infer_resistance_level(title));
            let start_date = item
                .get("start_date")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && parse_date_strict("start_date", s).is_ok())
                .map(str::to_string);
            let tags = item
                .get("tags")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(|t| t.trim().trim_start_matches('#').trim().to_string())
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let micro_step_0 = item
                .get("micro_step_0")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            candidates.push(AiDumpCandidate {
                title: title.to_string(),
                resistance_level,
                start_date,
                tags,
                micro_step_0,
            });
        }
        if candidates.is_empty() {
            return Err(DidaError::Validation(
                "AI organize_dump returned zero valid task candidates".into(),
            ));
        }
        Ok((candidates, true))
    }

    pub fn test_connection(cfg: &AiProviderConfig) -> Result<String> {
        let normalized = normalize_and_validate_config(&AiProviderConfig {
            enabled: true,
            ..cfg.clone()
        })?;
        call_openai_chat(&normalized, "Reply with OK.", "ping", 16)
    }
}

fn normalize_and_validate_config(cfg: &AiProviderConfig) -> Result<AiProviderConfig> {
    let base_url = cfg.base_url.trim().trim_end_matches('/').to_string();
    let model = cfg.model.trim().to_string();
    let api_key = cfg.api_key.trim().to_string();
    if api_key.chars().any(char::is_control) {
        return Err(DidaError::Validation(
            "api_key must not contain control characters".into(),
        ));
    }
    if cfg.enabled {
        if base_url.is_empty() {
            return Err(DidaError::Validation(
                "base_url cannot be empty when AI provider is enabled".into(),
            ));
        }
        let parsed = Url::parse(&base_url)
            .map_err(|e| DidaError::Validation(format!("invalid AI base_url '{base_url}': {e}")))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(DidaError::Validation(
                "AI base_url must use http or https scheme".into(),
            ));
        }
        if model.is_empty() {
            return Err(DidaError::Validation(
                "model cannot be empty when AI provider is enabled".into(),
            ));
        }
    }
    Ok(AiProviderConfig {
        enabled: cfg.enabled,
        preset: cfg.preset,
        base_url,
        model,
        api_key,
    })
}

fn build_http_agent() -> Agent {
    #[cfg(not(target_os = "android"))]
    let tls_provider = TlsProvider::NativeTls;
    #[cfg(target_os = "android")]
    let tls_provider = TlsProvider::Rustls;
    let tls = TlsConfig::builder().provider(tls_provider).build();
    Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .proxy(None)
        .timeout_global(Some(AI_HTTP_TIMEOUT))
        .build()
        .into()
}

fn call_openai_chat(
    cfg: &AiProviderConfig,
    system_prompt: &str,
    user_prompt: &str,
    max_tokens: u32,
) -> Result<String> {
    let endpoint = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let payload = json!({
        "model": cfg.model,
        "temperature": 0.3,
        "max_tokens": max_tokens,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ]
    });
    let body_str = serde_json::to_string(&payload)
        .map_err(|e| DidaError::Validation(format!("failed to encode AI request: {e}")))?;

    let agent = build_http_agent();
    let mut req = agent
        .post(&endpoint)
        .header("Content-Type", "application/json");
    if !cfg.api_key.trim().is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", cfg.api_key.trim()));
    }

    let mut resp = req
        .send(body_str.as_bytes())
        .map_err(|e| DidaError::Sync(format!("AI provider HTTP request failed: {e}")))?;
    let status = resp.status().as_u16();
    let raw_bytes = resp
        .body_mut()
        .with_config()
        .limit(AI_MAX_RESPONSE_BYTES)
        .read_to_vec()
        .map_err(|e| DidaError::Sync(format!("failed to read AI response body: {e}")))?;
    let raw_text = String::from_utf8_lossy(&raw_bytes).into_owned();

    if status == 401 || status == 403 {
        return Err(DidaError::Unauthorized(format!(
            "AI provider rejected credentials (HTTP {status})"
        )));
    }
    if !(200..300).contains(&status) {
        let snippet: String = raw_text.chars().take(240).collect();
        return Err(DidaError::Sync(format!(
            "AI provider returned HTTP {status}: {snippet}"
        )));
    }

    let parsed: Value = serde_json::from_str(&raw_text)
        .map_err(|e| DidaError::Validation(format!("invalid JSON from AI provider: {e}")))?;
    let content = parsed
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            DidaError::Validation("AI provider response missing choices[0].message.content".into())
        })?;
    Ok(content.to_string())
}

fn parse_json_from_llm(raw: &str) -> Result<Value> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return Ok(v);
    }
    // Strip ```json ... ``` or ``` ... ``` fences
    if let Some(start) = trimmed.find("```") {
        let after_fence = &trimmed[start + 3..];
        let body_start = after_fence
            .find('\n')
            .map(|idx| idx + 1)
            .unwrap_or(0);
        let rest = &after_fence[body_start..];
        if let Some(end) = rest.rfind("```") {
            let candidate = rest[..end].trim();
            if let Ok(v) = serde_json::from_str::<Value>(candidate) {
                return Ok(v);
            }
        }
    }
    // Fallback: slice outermost {...} or [...]
    for (open, close) in [('{', '}'), ('[', ']')] {
        if let (Some(s), Some(e)) = (trimmed.find(open), trimmed.rfind(close)) {
            if e > s {
                if let Ok(v) = serde_json::from_str::<Value>(&trimmed[s..=e]) {
                    return Ok(v);
                }
            }
        }
    }
    Err(DidaError::Validation(
        "could not parse structured JSON from AI response".into(),
    ))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;
    use crate::models::CreateTaskInput;

    fn spawn_one_shot_mock_ai(status_line: &str, response_body: &str) -> (u16, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let status_line = status_line.to_string();
        let response_body = response_body.to_string();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let header_end = loop {
                let n = stream.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break 0;
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
            let content_length = head
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    if k.trim().eq_ignore_ascii_case("content-length") {
                        v.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            let mut body = buf[header_end..].to_vec();
            while body.len() < content_length {
                let n = stream.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..n]);
            }
            let resp = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                response_body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            head
        });
        (port, handle)
    }

    #[test]
    fn ai_config_is_device_local_redacts_key_and_supports_offline_fallback() {
        let db = DidaDb::open_in_memory().unwrap();
        let pub0 = AiProviderRepo::load_public(&db).unwrap();
        assert!(!pub0.enabled);
        assert!(!pub0.has_api_key);

        let pub1 = AiProviderRepo::save_partial(
            &db,
            Some(false),
            Some(AiProviderPreset::Deepseek),
            None,
            None,
            Some("sk-secret-key".into()),
            false,
        )
        .unwrap();
        assert!(pub1.has_api_key);
        let debug_str = format!("{:?}", AiProviderRepo::load(&db).unwrap());
        assert!(!debug_str.contains("sk-secret-key"));

        // Zero sync_ops emitted
        let ops: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ops, 0);
        assert_eq!(db.current_hlc(), 0);

        // Offline scout when disabled
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "撰写季度架构报告".into(),
                resistance_level: ResistanceLevel::L3,
                ..Default::default()
            },
        )
        .unwrap();
        let scout = AiProviderRepo::scout_task(&db, &task.id).unwrap();
        assert!(!scout.used_ai);
        assert_eq!(scout.suggested_resistance, ResistanceLevel::L3);
        assert!(!scout.micro_step_0.is_empty());
        assert!(scout.prep_draft_md.contains("撰写季度架构报告"));

        // Offline dump organization
        let now_ms = 1_735_516_800_000_i64;
        let (cands, used_ai) = AiProviderRepo::organize_dump(
            &db,
            "1. 写年度方案 #工作\n2. 买咖啡豆 #生活",
            now_ms,
            "Asia/Shanghai",
        )
        .unwrap();
        assert!(!used_ai);
        assert_eq!(cands.len(), 2);
        assert_eq!(cands[0].resistance_level, ResistanceLevel::L3);
        assert!(cands[0].micro_step_0.is_some());
        assert_eq!(cands[1].resistance_level, ResistanceLevel::L1);
    }

    #[test]
    fn openai_compatible_scout_and_dump_work_with_fenced_json_and_auth_header() {
        let db = DidaDb::open_in_memory().unwrap();
        let task = TaskRepo::create(
            &db,
            CreateTaskInput {
                title: "准备述职 PPT".into(),
                resistance_level: ResistanceLevel::L3,
                ..Default::default()
            },
        )
        .unwrap();

        let scout_resp = json!({
            "choices": [{
                "message": {
                    "content": "```json\n{\"micro_step_0\":\"打开模板写下封面与目录 3 行\",\"prep_draft_md\":\"## 述职大纲\\n1. 核心成果\\n2. 复盘\",\"suggested_resistance\":\"l3\"}\n```"
                }
            }]
        })
        .to_string();
        let (port, handle) = spawn_one_shot_mock_ai("200 OK", &scout_resp);

        AiProviderRepo::save(
            &db,
            &AiProviderConfig {
                enabled: true,
                preset: AiProviderPreset::Custom,
                base_url: format!("http://127.0.0.1:{port}/v1"),
                model: "test-model".into(),
                api_key: "sk-loopback-token".into(),
            },
        )
        .unwrap();

        let scout = AiProviderRepo::scout_task(&db, &task.id).unwrap();
        let req_head = handle.join().unwrap();
        assert!(req_head.contains("POST /v1/chat/completions"));
        assert!(req_head.contains("Bearer sk-loopback-token"));
        assert!(scout.used_ai);
        assert_eq!(scout.micro_step_0, "打开模板写下封面与目录 3 行");
        assert!(scout.prep_draft_md.contains("述职大纲"));
        assert_eq!(scout.suggested_resistance, ResistanceLevel::L3);

        // Organize dump over mock server
        let dump_resp = json!({
            "choices": [{
                "message": {
                    "content": "[{\"title\":\"联系供应商对账\",\"resistance_level\":\"l2\",\"start_date\":\"2026-12-31\",\"tags\":[\"财务\"],\"micro_step_0\":\"导出上月流水表格\"}]"
                }
            }]
        })
        .to_string();
        let (port2, handle2) = spawn_one_shot_mock_ai("200 OK", &dump_resp);
        AiProviderRepo::save_partial(
            &db,
            Some(true),
            None,
            Some(format!("http://127.0.0.1:{port2}/v1")),
            None,
            None,
            false,
        )
        .unwrap();

        let (cands, used_ai) =
            AiProviderRepo::organize_dump(&db, "月底前找供应商把账对清楚", 1_735_516_800_000, "Asia/Shanghai")
                .unwrap();
        handle2.join().unwrap();
        assert!(used_ai);
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].title, "联系供应商对账");
        assert_eq!(cands[0].resistance_level, ResistanceLevel::L2);
        assert_eq!(cands[0].start_date.as_deref(), Some("2026-12-31"));
        assert_eq!(cands[0].tags, vec!["财务"]);
        assert_eq!(cands[0].micro_step_0.as_deref(), Some("导出上月流水表格"));
    }
}

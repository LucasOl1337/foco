//! Internationalization (i18n) with built-in English and on-demand language packs.
//!
//! English (`en`) is compiled into the binary as the default language and
//! per-key fallback. Packs for the 10 most spoken languages are downloaded on
//! demand from the official mirror and verified via SHA-256 against
//! `manifest.json` before being saved to `<state_dir>/i18n/<code>.json`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::base;
use crate::sessoes::Loja;

pub const DEFAULT_I18N_URL: &str = "https://ia.symbiose.si/i18n/foco/v1";
pub const FALLBACK_I18N_URL: &str = "https://lucasol1337.github.io/foco/i18n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LanguageInfo {
    pub code: &'static str,
    pub native_name: &'static str,
    pub english_name: &'static str,
}

/// The 10 most widely spoken downloadable language packs (English is built-in).
pub const LANGUAGES: [LanguageInfo; 10] = [
    LanguageInfo {
        code: "zh",
        native_name: "中文",
        english_name: "Chinese",
    },
    LanguageInfo {
        code: "hi",
        native_name: "हिन्दी",
        english_name: "Hindi",
    },
    LanguageInfo {
        code: "es",
        native_name: "Español",
        english_name: "Spanish",
    },
    LanguageInfo {
        code: "fr",
        native_name: "Français",
        english_name: "French",
    },
    LanguageInfo {
        code: "ar",
        native_name: "العربية",
        english_name: "Arabic",
    },
    LanguageInfo {
        code: "bn",
        native_name: "বাংলা",
        english_name: "Bengali",
    },
    LanguageInfo {
        code: "pt",
        native_name: "Português",
        english_name: "Portuguese",
    },
    LanguageInfo {
        code: "ru",
        native_name: "Русский",
        english_name: "Russian",
    },
    LanguageInfo {
        code: "ur",
        native_name: "اردو",
        english_name: "Urdu",
    },
    LanguageInfo {
        code: "id",
        native_name: "Bahasa Indonesia",
        english_name: "Indonesian",
    },
];

/// Built-in English catalog (default + per-key fallback).
pub const EN_KEYS: &[(&str, &str)] = &[
    ("app.name", "Foco"),
    ("app.tagline", "Focus sprints & adaptive music in the terminal"),
    ("app.min_size", "Foco needs 48 columns × 24 lines."),
    ("app.resize_hint", "Resize your terminal. Ctrl+Q quits."),
    ("setup.goal_label", "Goal (optional)"),
    ("setup.duration_label", "Duration (optional)"),
    ("setup.duration_placeholder", "e.g. 25m or 1h30"),
    ("setup.start_focus", "Start focus"),
    ("setup.open_player", "Open player"),
    ("setup.music_prefix", "Music"),
    ("setup.no_music", "No music"),
    ("setup.shortcuts_edit", "History   Extend   Curator"),
    ("setup.shortcuts_nav", "H History  E Extend  C Curator"),
    ("setup.hint_duration", "Enter duration"),
    ("setup.hint_player", "Enter opens player"),
    ("setup.hint_start", "Enter starts"),
    ("setup.hint_tab", "Tab navigates"),
    ("setup.hint_esc", "Esc shortcuts"),
    ("setup.hint_quit", "Ctrl+Q quits"),
    ("setup.empty_library_hint", "Empty library · Press M to add tracks or C for Taste Curator"),
    ("sprint.goal", "Goal"),
    ("sprint.done", "DONE"),
    ("sprint.paused", "Paused"),
    ("sprint.confirm_quit", "Press Q again to end the sprint."),
    ("sprint.end_error", "Could not end the sprint."),
    ("sprint.outcome_prompt", "Did you finish what you planned?"),
    ("sprint.outcome_yes", "yes"),
    ("sprint.outcome_part", "partly"),
    ("sprint.outcome_no", "no"),
    ("sprint.extend_btn", "Extend  E"),
    ("sprint.reuse_btn", "Reuse goal  ↵"),
    ("sprint.done_hints", "N new sprint · H history · Q quit"),
    ("sprint.extend_title", "EXTEND SPRINT"),
    ("sprint.more_time", "MORE TIME"),
    ("sprint.time_hint", "Minutes or hours: 15m, 1h, 1h30"),
    ("sprint.add_time", "Add time  ↵"),
    ("sprint.extend_footer", "Esc cancels · after finish, starts a continuation"),
    ("sprint.no_goal", "No goal"),
    ("player.choose_music", "Choose music"),
    ("player.configure_sprint", "Configure sprint"),
    ("player.hints", "M music · C curator · J DJ · ? shortcuts"),
    ("player.audio_elsewhere", "Audio in another window"),
    ("player.opening", "Opening…"),
    ("player.buffering", "Buffering…"),
    ("player.reconnecting", "Reconnecting…"),
    ("player.paused", "Paused"),
    ("player.dj_thinking", "DJ thinking…"),
    ("music.title", "♫  Music for focus"),
    ("music.reorder_title", "♫  Reorder music"),
    ("music.selected", "Selected"),
    ("music.start_from", "Start"),
    ("music.from_link", "Link timestamp"),
    ("music.from_start", "From beginning"),
    ("music.volume", "Volume"),
    ("music.trials", "Trials"),
    ("music.empty_library", "No tracks yet · Press A to add URL/file or C for Taste Curator"),
    ("music.empty_trials", "No pending trials · Press C to discover with Taste Curator"),
    ("music.approve_confirm", "Press A again to approve and recalibrate weights."),
    ("music.download_confirm", "Press D again to download track."),
    ("music.reject_confirm", "Press X again to reject and recalibrate weights."),
    ("music.delete_confirm", "Press X again to exclude track."),
    ("music.approved", "Approved"),
    ("music.rejected", "Trial rejected · weights updated"),
    ("music.excluded", "Track excluded"),
    ("music.downloading", "Downloading for offline playback…"),
    ("music.download_failed", "Download failed. D D retries."),
    ("music.actions_hint", "A add · R reorder · T Trials · C Curator · J DJ"),
    ("music.trials_hint", "A A approve · X X reject · D D download"),
    ("music.track_hint", "D D download · X X exclude · A add · ⤓ offline"),
    ("music.add_title", "ADD TRACK TO PERSONAL LIBRARY"),
    ("music.add_url_label", "URL (YouTube/yt-dlp) or local audio file path:"),
    ("music.add_name_label", "Title (optional, auto-detected if blank):"),
    ("music.add_cat_label", "Category (e.g. Rock, Ambient, Electronic):"),
    ("music.add_hint", "Tab switches field · Enter saves · Esc cancels"),
    ("music.add_saved", "Track added to your library"),
    ("music.add_invalid", "Enter a valid http(s) URL or existing local audio file."),
    ("dj.title", "♫ DJ Mode"),
    ("dj.thinking", "thinking"),
    ("dj.queue", "Queue"),
    ("dj.chat", "Chat"),
    ("dj.you", "You"),
    ("dj.placeholder", "Ask the DJ…"),
    ("dj.welcome_1", "Describe the mood or energy you want."),
    ("dj.welcome_2", "e.g. \"vocal energy to ship\" or"),
    ("dj.welcome_3", "\"calm spatial ambient for deep reading\""),
    ("dj.welcome_cmds", "Commands: /weights /queue /skip /clear /off"),
    ("dj.footer_hint", "Enter sends · /weights · /clear · Esc closes"),
    ("dj.empty_queue", "No DJ queue yet. Tell me the mood you want."),
    ("dj.turned_off", "DJ Mode turned off. Standard selector order restored."),
    ("dj.offline_fallback", "Gateway offline/quota reached — built queue locally with Weight Engine."),
    ("curator.title", "✦ Taste Curator · Weight Engine (100 pts)"),
    ("curator.intro", "9 criteria sum to 100 pts (Emotion, Vocals, Structure, Dynamics, Identity, Beat, Timbre, Style, Genre). Share 2-5 favorite tracks, artists, or a mood to seed Trials."),
    ("curator.placeholder", "Type 2-5 favorite songs/artists or mood…"),
    ("curator.thinking", "curating & resolving…"),
    ("curator.footer", "Enter sends · /weights · T open Trials · Esc closes"),
    ("curator.offline_fallback", "Gateway offline or daily quota reached — use A to add tracks manually; local Weight Engine remains active."),
    ("curator.added_trials", "Added to Trials"),
    ("history.title", "History"),
    ("history.back", "Esc back"),
    ("history.empty", "No sessions yet. Completed or stopped sprints appear here."),
    ("about.footer", "More free projects · About [V]"),
    ("about.support", "☕ Support"),
    ("about.title", "About Foco & Free Projects"),
    ("about.subtitle", "Open-source (AGPL-3.0) · Zero tracking in the binary · Local Personal Layer"),
    ("about.close", "Esc or V closes"),
    ("status.free", "Free: no sprint in progress."),
    ("status.running", "Focusing"),
    ("status.paused", "Paused"),
    ("status.remaining", "remaining"),
    ("status.ends", "ends"),
];

pub fn en_text(key: &str) -> Option<&'static str> {
    EN_KEYS.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

pub fn language_info(code: &str) -> Option<LanguageInfo> {
    let norm = code.trim().to_lowercase();
    LANGUAGES.iter().copied().find(|l| l.code == norm)
}

pub fn pack_dir(state_root: &Path) -> PathBuf {
    state_root.join("i18n")
}

pub fn pack_path(state_root: &Path, code: &str) -> PathBuf {
    pack_dir(state_root).join(format!("{}.json", code.trim().to_lowercase()))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Active i18n bundle with per-key fallback to built-in English.
#[derive(Debug, Clone)]
pub struct I18n {
    pub lang: String,
    strings: HashMap<String, String>,
}

impl Default for I18n {
    fn default() -> Self {
        Self::english()
    }
}

impl I18n {
    pub fn english() -> Self {
        I18n {
            lang: "en".to_string(),
            strings: HashMap::new(),
        }
    }

    pub fn detect_lang(loja: &Loja) -> String {
        if let Ok(env_lang) = std::env::var("FOCO_LANG") {
            let clean = env_lang.trim().to_lowercase();
            if !clean.is_empty() {
                return clean;
            }
        }
        let prefs = loja.prefs();
        let saved = base::texto(&prefs, "lang");
        if !saved.is_empty() {
            return saved.trim().to_lowercase();
        }
        let legacy = base::texto(&prefs, "idioma");
        if !legacy.is_empty() {
            return legacy.trim().to_lowercase();
        }
        "en".to_string()
    }

    pub fn load(state_root: &Path, lang: &str) -> Self {
        let code = lang.trim().to_lowercase();
        if code.is_empty() || code == "en" {
            return Self::english();
        }
        let path = pack_path(state_root, &code);
        let Some(Value::Object(map)) = base::ler_json(&path) else {
            return I18n {
                lang: "en".to_string(),
                strings: HashMap::new(),
            };
        };
        let mut strings = HashMap::new();
        for (k, v) in map {
            if let Some(s) = v.as_str() {
                if !s.is_empty() {
                    strings.insert(k, s.to_string());
                }
            }
        }
        I18n {
            lang: code,
            strings,
        }
    }

    pub fn from_store(loja: &Loja) -> Self {
        let lang = Self::detect_lang(loja);
        Self::load(&loja.raiz, &lang)
    }

    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        if let Some(val) = self.strings.get(key) {
            return val.as_str();
        }
        en_text(key).unwrap_or(key)
    }

    pub fn installed_packs(state_root: &Path) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(pack_dir(state_root)) else {
            return Vec::new();
        };
        let mut codes: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter_map(|n| n.strip_suffix(".json").map(String::from))
            .filter(|c| language_info(c).is_some())
            .collect();
        codes.sort();
        codes
    }
}

pub fn base_urls() -> Vec<String> {
    if let Ok(custom) = std::env::var("FOCO_I18N_URL") {
        let clean = custom.trim().trim_end_matches('/').to_string();
        if !clean.is_empty() {
            return vec![clean];
        }
    }
    vec![DEFAULT_I18N_URL.to_string(), FALLBACK_I18N_URL.to_string()]
}

fn fetch_bytes(url: &str, timeout_secs: f64) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs_f64(timeout_secs))
        .try_proxy_from_env(true)
        .build();
    match agent.get(url).set("Accept", "application/json").call() {
        Ok(resp) => {
            let mut buf = Vec::new();
            use std::io::Read;
            resp.into_reader()
                .take(2 * 1024 * 1024)
                .read_to_end(&mut buf)
                .map_err(|e| e.to_string())?;
            Ok(buf)
        }
        Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {code}")),
        Err(ureq::Error::Transport(e)) => Err(e.kind().to_string()),
    }
}

/// Extracts expected SHA-256 hex digest for `code` from a parsed `manifest.json`.
pub fn expected_sha256(manifest: &Value, code: &str) -> Option<String> {
    if let Some(packs) = manifest.get("packs").and_then(Value::as_object) {
        if let Some(entry) = packs.get(code).and_then(Value::as_object) {
            if let Some(hash) = entry.get("sha256").and_then(Value::as_str) {
                return Some(hash.trim().to_lowercase());
            }
        }
    }
    if let Some(list) = manifest.get("packs").and_then(Value::as_array) {
        for item in list {
            if item.get("code").and_then(Value::as_str) == Some(code) {
                if let Some(hash) = item.get("sha256").and_then(Value::as_str) {
                    return Some(hash.trim().to_lowercase());
                }
            }
        }
    }
    None
}

/// Validates downloaded pack bytes against `expected_hash` and JSON structure.
pub fn verify_and_save_pack(
    state_root: &Path,
    code: &str,
    bytes: &[u8],
    expected_hash: &str,
) -> Result<PathBuf, String> {
    let actual = sha256_hex(bytes);
    if actual != expected_hash.trim().to_lowercase() {
        return Err(format!(
            "SHA-256 mismatch for '{code}': expected {expected_hash}, got {actual}"
        ));
    }
    let parsed: Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("Invalid JSON in language pack '{code}': {e}"))?;
    let Some(obj) = parsed.as_object() else {
        return Err(format!("Language pack '{code}' must be a JSON object."));
    };
    if obj.is_empty() || !obj.values().all(Value::is_string) {
        return Err(format!(
            "Language pack '{code}' must map keys to non-null strings."
        ));
    }
    let dest = pack_path(state_root, code);
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|e| format!("Language pack '{code}' is not valid UTF-8: {e}"))?;
    base::gravar_texto(&dest, &text).map_err(|e| e.to_string())?;
    Ok(dest)
}

/// Downloads `manifest.json` + `<code>.json`, verifies SHA-256, and stores locally.
pub fn install_pack(state_root: &Path, code: &str, urls: &[String]) -> Result<PathBuf, String> {
    let code = code.trim().to_lowercase();
    if code == "en" {
        return Err("English ('en') is built into the binary and needs no download.".into());
    }
    if language_info(&code).is_none() {
        return Err(format!(
            "Unsupported language '{code}'. Run 'foco lang list' to see supported codes."
        ));
    }
    let mut errors = Vec::new();
    for base_url in urls {
        let root = base_url.trim_end_matches('/');
        let manifest_url = format!("{root}/manifest.json");
        let manifest_bytes = match fetch_bytes(&manifest_url, 15.0) {
            Ok(b) => b,
            Err(e) => {
                errors.push(format!("{root}: manifest {e}"));
                continue;
            }
        };
        let manifest: Value = match serde_json::from_slice(&manifest_bytes) {
            Ok(v) => v,
            Err(e) => {
                errors.push(format!("{root}: invalid manifest ({e})"));
                continue;
            }
        };
        let Some(expected) = expected_sha256(&manifest, &code) else {
            errors.push(format!("{root}: '{code}' missing in manifest.json"));
            continue;
        };
        let pack_url = format!("{root}/{code}.json");
        let pack_bytes = match fetch_bytes(&pack_url, 15.0) {
            Ok(b) => b,
            Err(e) => {
                errors.push(format!("{root}: pack {e}"));
                continue;
            }
        };
        return verify_and_save_pack(state_root, &code, &pack_bytes, &expected);
    }
    Err(format!(
        "Could not install language pack '{code}': {}",
        errors.join("; ")
    ))
}

const LANG_USAGE: &str = "Manage on-demand i18n language packs:

  foco lang list             List built-in and downloadable language packs
  foco lang install <CODE>   Download and SHA-256 verify a language pack
  foco lang set <CODE>       Activate language (en or installed pack)
  foco lang status           Show active language and pack directory";

pub fn cli_lang(args: &[String], loja: &Loja) -> i32 {
    let sub = args.first().map(String::as_str).unwrap_or("status");
    match sub {
        "-h" | "--help" | "help" => {
            println!("{LANG_USAGE}");
            0
        }
        "list" | "listar" => {
            let active = I18n::detect_lang(loja);
            let installed = I18n::installed_packs(&loja.raiz);
            println!(
                "  en  English (built-in){}",
                if active == "en" { "  [active]" } else { "" }
            );
            for lang in LANGUAGES {
                let is_installed = installed.iter().any(|c| c == lang.code);
                let mark = if active == lang.code {
                    "  [active]"
                } else if is_installed {
                    "  [installed]"
                } else {
                    ""
                };
                println!(
                    "  {}  {} ({}){}",
                    lang.code, lang.native_name, lang.english_name, mark
                );
            }
            0
        }
        "status" => {
            let active = I18n::detect_lang(loja);
            let installed = I18n::installed_packs(&loja.raiz);
            let loaded = I18n::load(&loja.raiz, &active);
            println!("Active language: {}", loaded.lang);
            println!("Packs directory: {}", pack_dir(&loja.raiz).display());
            if installed.is_empty() {
                println!("Installed packs: none (English built-in)");
            } else {
                println!("Installed packs: {}", installed.join(", "));
            }
            0
        }
        "install" | "instalar" => {
            let Some(code) = args.get(1) else {
                eprintln!("Use: foco lang install <CODE>");
                return 2;
            };
            match install_pack(&loja.raiz, code, &base_urls()) {
                Ok(dest) => {
                    println!(
                        "Installed language pack '{}' at {} (SHA-256 verified).",
                        code.trim().to_lowercase(),
                        dest.display()
                    );
                    println!(
                        "Activate with: foco lang set {}",
                        code.trim().to_lowercase()
                    );
                    0
                }
                Err(err) => {
                    eprintln!("{err}");
                    1
                }
            }
        }
        "set" | "usar" => {
            let Some(code) = args.get(1) else {
                eprintln!("Use: foco lang set <CODE>");
                return 2;
            };
            let code = code.trim().to_lowercase();
            if code != "en" {
                if language_info(&code).is_none() {
                    eprintln!(
                        "Unsupported language '{code}'. Run 'foco lang list' to see supported codes."
                    );
                    return 2;
                }
                if !pack_path(&loja.raiz, &code).is_file() {
                    eprintln!(
                        "Language pack '{code}' is not installed yet. Run 'foco lang install {code}' first."
                    );
                    return 1;
                }
            }
            loja.salvar_prefs(&[("lang", json!(code))]);
            println!("Active language set to '{code}'.");
            0
        }
        _ => {
            eprintln!("{LANG_USAGE}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_fallback_and_local_pack_loading() {
        let dir = base::pasta_de_teste("i18n-load");
        let pack = json!({
            "setup.start_focus": "Iniciar foco",
            "setup.no_music": "Sem música"
        });
        let bytes = serde_json::to_vec_pretty(&pack).unwrap();
        let digest = sha256_hex(&bytes);
        verify_and_save_pack(&dir, "pt", &bytes, &digest).unwrap();

        let i18n = I18n::load(&dir, "pt");
        assert_eq!(i18n.lang, "pt");
        assert_eq!(i18n.t("setup.start_focus"), "Iniciar foco");
        assert_eq!(i18n.t("setup.no_music"), "Sem música");
        // Missing key falls back cleanly to built-in English.
        assert_eq!(i18n.t("setup.open_player"), "Open player");
    }

    #[test]
    fn sha256_mismatch_is_rejected_and_not_written() {
        let dir = base::pasta_de_teste("i18n-bad-sha");
        let bytes = br#"{"setup.start_focus": "Iniciar"}"#;
        let err = verify_and_save_pack(&dir, "es", bytes, "0000deadbeef").unwrap_err();
        assert!(err.contains("SHA-256 mismatch"), "{err}");
        assert!(!pack_path(&dir, "es").exists());
    }

    #[test]
    fn docs_i18n_packs_match_manifest_sha256_and_all_en_keys() {
        let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/i18n/manifest.json");
        if !manifest_path.is_file() {
            return;
        }
        let manifest = base::ler_json(&manifest_path).expect("valid docs/i18n/manifest.json");
        for lang in LANGUAGES {
            let expected = expected_sha256(&manifest, lang.code)
                .unwrap_or_else(|| panic!("missing {} in manifest.json", lang.code));
            let file_path =
                Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("docs/i18n/{}.json", lang.code));
            let bytes = std::fs::read(&file_path)
                .unwrap_or_else(|e| panic!("missing {}: {e}", file_path.display()));
            assert_eq!(
                sha256_hex(&bytes),
                expected,
                "SHA-256 mismatch for docs/i18n/{}.json",
                lang.code
            );
            let parsed: Value = serde_json::from_slice(&bytes).unwrap();
            let obj = parsed.as_object().unwrap();
            for (key, _) in EN_KEYS {
                assert!(
                    obj.get(*key)
                        .and_then(Value::as_str)
                        .is_some_and(|v| !v.is_empty()),
                    "missing key '{key}' in docs/i18n/{}.json",
                    lang.code
                );
            }
        }
    }
}

//! Integration tests for Foco v1.0.0 CLI, Personal Layer compatibility, i18n SHA-256 verification,
//! manual track addition, bilingual commands, and zero-tracking offline behavior.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use serde_json::{json, Value};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_foco"))
}

fn temp_dir(label: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "foco-it-{}-{}-{label}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_foco(root: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(bin());
    cmd.args(args)
        .env("FOCO_STATE_DIR", root.join("state"))
        .env("FOCO_CONFIG_DIR", root.join("config"))
        .env("FOCO_CACHE_DIR", root.join("cache"))
        .env("FOCO_EFEITOS", "")
        .env("FOCO_LINKS", "0")
        .env_remove("FOCO_LANG")
        .env_remove("FOCO_DJ_URL")
        .env_remove("FOCO_DJ_KEY")
        .env_remove("FOCO_DJ_MODEL")
        .env_remove("FOCO_CURATOR_URL")
        .env_remove("FOCO_CURATOR_KEY")
        .env_remove("FOCO_CURATOR_MODEL")
        .env_remove("FOCO_SUPPORT_URL");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.output().expect("failed running foco binary")
}

#[test]
fn selftest_and_autoteste_succeed_on_clean_empty_state() {
    let root = temp_dir("selftest");
    for cmd in ["selftest", "autoteste"] {
        let out = run_foco(&root, &[cmd], &[]);
        assert!(
            out.status.success(),
            "{cmd} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn cli_add_url_and_local_audio_file_to_personal_tracks_json() {
    let root = temp_dir("cli-add");
    let local_wav = root.join("rain-ambient.wav");
    std::fs::write(&local_wav, b"RIFF0000WAVE").unwrap();

    let out1 = run_foco(
        &root,
        &[
            "add",
            "https://www.youtube.com/watch?v=abc12345678",
            "--name",
            "Focus Horizon",
            "--category",
            "Electronic",
            "--subcategory",
            "Synthwave",
        ],
        &[],
    );
    assert!(
        out1.status.success(),
        "{}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let stdout1 = String::from_utf8_lossy(&out1.stdout);
    assert!(stdout1.contains("Focus Horizon"), "{stdout1}");

    let out2 = run_foco(&root, &["add", local_wav.to_str().unwrap(), "--trial"], &[]);
    assert!(
        out2.status.success(),
        "{}",
        String::from_utf8_lossy(&out2.stderr)
    );

    let tracks_file = root.join("state/tracks.json");
    assert!(tracks_file.is_file());
    let tracks: Value =
        serde_json::from_str(&std::fs::read_to_string(&tracks_file).unwrap()).unwrap();
    let arr = tracks.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    assert_eq!(arr[0]["name"], json!("Focus Horizon"));
    assert_eq!(arr[0]["category"], json!("Electronic"));
    assert_eq!(arr[0]["subcategory"], json!("Synthwave"));
    assert_eq!(arr[1]["name"], json!("rain ambient"));
    assert_eq!(arr[1]["trial"], json!(true));
}

#[test]
fn bilingual_sprint_lifecycle_and_zero_tracking_offline_speed() {
    let root = temp_dir("lifecycle");
    let start = Instant::now();
    // Point gateway & i18n to dead port to guarantee zero background network calls on sprint/status
    let env = [
        ("FOCO_GATEWAY_URL", "http://127.0.0.1:1"),
        ("FOCO_I18N_URL", "http://127.0.0.1:1"),
    ];

    let out = run_foco(&root, &["25m", "Build release"], &env);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("Build release"));

    let st = run_foco(&root, &["status", "--json"], &env);
    assert!(st.status.success());
    let parsed: Value = serde_json::from_slice(&st.stdout).unwrap();
    assert_eq!(parsed["em_foco"], json!(true));
    assert_eq!(parsed["motivo"], json!("Build release"));

    // Pause via English, resume via Portuguese alias
    assert!(run_foco(&root, &["pause"], &env).status.success());
    let st_paused: Value =
        serde_json::from_slice(&run_foco(&root, &["status", "--json"], &env).stdout).unwrap();
    assert_eq!(st_paused["estado"], json!("paused"));

    assert!(run_foco(&root, &["continuar"], &env).status.success());
    assert!(run_foco(&root, &["extend", "5m"], &env).status.success());
    assert!(run_foco(&root, &["parar"], &env).status.success());

    let st_after: Value =
        serde_json::from_slice(&run_foco(&root, &["status", "--json"], &env).stdout).unwrap();
    assert_eq!(st_after["estado"], json!("livre"));
    // Entire offline sprint cycle completes quickly without ever touching the network
    assert!(start.elapsed().as_secs_f64() < 5.0);
}

#[test]
fn i18n_cli_install_verifies_sha256_and_rejects_tampered_pack() {
    let root = temp_dir("i18n-cli");
    let docs_i18n = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/i18n");
    let manifest_bytes = std::fs::read(docs_i18n.join("manifest.json")).unwrap();
    let pt_bytes = std::fs::read(docs_i18n.join("pt.json")).unwrap();
    let es_tampered = br#"{"app.name": "TAMPERED"}"#.to_vec();

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        // Serve 4 HTTP requests: manifest + pt.json (valid), then manifest + es.json (tampered)
        for _ in 0..4 {
            let (mut conn, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let n = conn.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .unwrap_or("")
                .split(' ')
                .nth(1)
                .unwrap_or("");
            let body: &[u8] = match path {
                "/manifest.json" => &manifest_bytes,
                "/pt.json" => &pt_bytes,
                "/es.json" => &es_tampered,
                _ => b"{}",
            };
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            conn.write_all(hdr.as_bytes()).unwrap();
            conn.write_all(body).unwrap();
        }
    });

    let url = format!("http://127.0.0.1:{port}");
    let env = [("FOCO_I18N_URL", url.as_str())];

    let ok = run_foco(&root, &["lang", "install", "pt"], &env);
    assert!(
        ok.status.success(),
        "pt install failed: {}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(root.join("state/i18n/pt.json").is_file());

    let set_pt = run_foco(&root, &["lang", "set", "pt"], &env);
    assert!(set_pt.status.success());

    let status = run_foco(&root, &["lang", "status"], &env);
    assert!(String::from_utf8_lossy(&status.stdout).contains("Active language: pt"));

    // Tampered es.json must be rejected by SHA-256 check!
    let bad = run_foco(&root, &["lang", "install", "es"], &env);
    assert!(!bad.status.success());
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("SHA-256 mismatch"),
        "{}",
        String::from_utf8_lossy(&bad.stderr)
    );
    assert!(!root.join("state/i18n/es.json").exists());

    server.join().unwrap();
}

#[test]
fn own_ai_model_is_saved_shown_switched_and_removed_without_leaking_the_key() {
    let root = temp_dir("own-ai");
    let texto = |saida: &Output| {
        format!(
            "{}{}",
            String::from_utf8_lossy(&saida.stdout),
            String::from_utf8_lossy(&saida.stderr)
        )
    };
    let usar = run_foco(
        &root,
        &[
            "ai",
            "use",
            "9router",
            "--url",
            "http://127.0.0.1:9/v1",
            "--key-env",
            "MY_ROUTER_KEY",
            "--model",
            "cc/claude-opus-5-6(medium)",
        ],
        &[("MY_ROUTER_KEY", "top-secret-value")],
    );
    assert!(usar.status.success(), "{}", texto(&usar));
    let arquivo = root.join("config/ia.json");
    let gravado = std::fs::read_to_string(&arquivo).unwrap();
    assert!(gravado.contains("MY_ROUTER_KEY") && !gravado.contains("top-secret-value"));

    let trocar = run_foco(&root, &["ai", "model", "other-model", "--for", "dj"], &[]);
    assert!(trocar.status.success(), "{}", texto(&trocar));
    let estado = texto(&run_foco(&root, &["ai"], &[]));
    assert!(
        estado.contains("other-model") && estado.contains("claude-opus-5-6(medium)"),
        "{estado}"
    );

    // Nothing listens there: the test must fail loudly and never print the key.
    let teste = run_foco(
        &root,
        &["ai", "test"],
        &[("MY_ROUTER_KEY", "top-secret-value")],
    );
    assert!(!teste.status.success());
    assert!(!texto(&teste).contains("top-secret-value"));

    assert!(run_foco(&root, &["ai", "off"], &[]).status.success());
    let dados: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&arquivo).unwrap()).unwrap();
    assert!(dados.get("dj").is_none() && dados.get("curator").is_none());
}

#[test]
fn legacy_personal_layer_files_load_cleanly() {
    let root = temp_dir("legacy");
    let state = root.join("state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("preferencias.json"),
        r#"{"musica": "Legacy Track", "volume": 55, "from_link": true}"#,
    )
    .unwrap();
    std::fs::write(
        state.join("tracks.json"),
        r#"[{"name": "Legacy Track", "url": "https://example.com/legacy", "category": "Rock", "duration": 210}]"#,
    )
    .unwrap();
    std::fs::write(
        state.join("dj.json"),
        r#"{"active": true, "mood": "Deep Focus", "mode": "foco_eletronico", "queue": ["Legacy Track"], "queue_index": 0}"#,
    )
    .unwrap();
    std::fs::write(
        state.join("historico.jsonl"),
        "{\"id\": \"20261201-100000-11aa\", \"projeto\": \"Alpha\", \"motivo\": \"Legacy sprint\", \"planejado_s\": 1500, \"focado_s\": 1500, \"status\": \"concluida\", \"inicio\": \"2026-12-01T10:00:00-03:00\", \"fim\": \"2026-12-01T10:25:00-03:00\", \"musica\": \"Legacy Track\"}\n",
    )
    .unwrap();

    let hist = run_foco(&root, &["history"], &[]);
    assert!(hist.status.success());
    let out = String::from_utf8_lossy(&hist.stdout);
    assert!(out.contains("Legacy sprint"), "{out}");

    let selftest = run_foco(&root, &["selftest"], &[]);
    assert!(selftest.status.success());
}

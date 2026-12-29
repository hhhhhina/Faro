use std::net::SocketAddr;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use dida_core::{
    DeviceRegistry, DidaDb, DidaError, LanSyncServer, LanSyncServerConfig, LanSyncStatus,
    PairedDevice, PairingSessionPublic, SyncEngine, VaultCrypto, WebDavConfig, WebDavConfigRepo,
    WebDavPublicConfig, WebDavSyncAdapter, WebDavSyncSummary, MDNS_SERVICE_TYPE,
};
use serde::{Deserialize, Serialize};

pub const DEFAULT_LAN_SYNC_PORT: u16 = 47821;
const MIN_WEBDAV_INTERVAL_SEC: u64 = 30;
const WEBDAV_POLL_SLEEP: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopSyncStatus {
    pub device_id: String,
    pub vault_fingerprint: String,
    pub latest_seq: i64,
    pub lan: LanSyncStatus,
    pub paired_devices: Vec<PairedDevice>,
    pub webdav: WebDavPublicConfig,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct WebDavConfigInput {
    pub enabled: bool,
    pub base_url: String,
    pub username: String,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub clear_password: bool,
    pub remote_root: String,
    pub auto_sync_interval_sec: u64,
}

impl std::fmt::Debug for WebDavConfigInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebDavConfigInput")
            .field("enabled", &self.enabled)
            .field("base_url", &self.base_url)
            .field("username", &self.username)
            .field(
                "password",
                &self.password.as_ref().map(|_| "[REDACTED]"),
            )
            .field("clear_password", &self.clear_password)
            .field("remote_root", &self.remote_root)
            .field("auto_sync_interval_sec", &self.auto_sync_interval_sec)
            .finish()
    }
}

pub fn resolve_webdav_config(
    existing: &WebDavConfig,
    input: &WebDavConfigInput,
) -> Result<WebDavConfig, String> {
    let incoming_non_empty = input
        .password
        .as_deref()
        .is_some_and(|p| !p.is_empty());
    if input.clear_password && incoming_non_empty {
        return Err("cannot specify both a password and clear_password=true".into());
    }
    let password = if input.clear_password {
        String::new()
    } else if incoming_non_empty {
        input.password.clone().unwrap_or_default()
    } else {
        existing.password.clone()
    };
    Ok(WebDavConfig {
        enabled: input.enabled,
        base_url: input.base_url.clone(),
        username: input.username.clone(),
        password,
        remote_root: input.remote_root.clone(),
        auto_sync_interval_sec: input.auto_sync_interval_sec,
    })
}

fn run_webdav_serialized<F, R>(sync_lock: &Mutex<()>, f: F) -> R
where
    F: FnOnce() -> R,
{
    let _guard = sync_lock.lock().unwrap_or_else(|e| e.into_inner());
    f()
}

fn try_run_webdav_tick<F, R>(sync_lock: &Mutex<()>, f: F) -> Option<R>
where
    F: FnOnce() -> R,
{
    let _guard = match sync_lock.try_lock() {
        Ok(guard) => guard,
        Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return None,
    };
    Some(f())
}

struct WebDavWorker {
    stop_state: Arc<(Mutex<bool>, Condvar)>,
    handle: Option<JoinHandle<()>>,
}

impl WebDavWorker {
    fn start(
        db: Arc<DidaDb>,
        lan: Arc<Mutex<Option<LanSyncServer>>>,
        webdav_sync_lock: Arc<Mutex<()>>,
        on_remote_applied: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        let stop_state = Arc::new((Mutex::new(false), Condvar::new()));
        let stop_worker = Arc::clone(&stop_state);
        let handle = thread::Builder::new()
            .name("dida-webdav-sync".into())
            .spawn(move || {
                let mut last_attempt = Instant::now();
                loop {
                    let should_stop = {
                        let (lock, cvar) = &*stop_worker;
                        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                        if *guard {
                            true
                        } else {
                            let (guard, _) = cvar
                                .wait_timeout(guard, WEBDAV_POLL_SLEEP)
                                .unwrap_or_else(|e| e.into_inner());
                            *guard
                        }
                    };
                    if should_stop {
                        break;
                    }

                    let cfg = match WebDavConfigRepo::load(&db) {
                        Ok(cfg) => cfg,
                        Err(err) => {
                            eprintln!("[dida-app] warning: failed to load WebDAV config: {err}");
                            continue;
                        }
                    };
                    if !cfg.enabled || cfg.base_url.trim().is_empty() {
                        continue;
                    }
                    let interval =
                        Duration::from_secs(cfg.auto_sync_interval_sec.max(MIN_WEBDAV_INTERVAL_SEC));
                    if last_attempt.elapsed() < interval {
                        continue;
                    }

                    last_attempt = Instant::now();
                    let Some(sync_result) = try_run_webdav_tick(&webdav_sync_lock, || {
                        WebDavSyncAdapter::sync_now(&db, &cfg)
                    }) else {
                        continue;
                    };
                    match sync_result {
                        Ok(summary) => {
                            if summary.applied_ops > 0 {
                                (on_remote_applied)();
                                notify_lan_handle(&lan);
                            }
                        }
                        Err(err) => {
                            eprintln!("[dida-app] warning: periodic WebDAV sync failed: {err}");
                        }
                    }
                }
            })
            .map_err(|err| {
                eprintln!("[dida-app] warning: failed to spawn WebDAV sync worker: {err}");
            })
            .ok()?;

        Some(Self {
            stop_state,
            handle: Some(handle),
        })
    }

    fn shutdown(&mut self) {
        {
            let (lock, cvar) = &*self.stop_state;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            *guard = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub struct SyncService {
    lan: Arc<Mutex<Option<LanSyncServer>>>,
    webdav_sync_lock: Arc<Mutex<()>>,
    webdav_worker: Mutex<Option<WebDavWorker>>,
}

impl SyncService {
    pub fn start(
        db: Arc<DidaDb>,
        on_remote_applied: Arc<dyn Fn() + Send + Sync>,
        enable_daemons: bool,
    ) -> Self {
        if !enable_daemons {
            return Self {
                lan: Arc::new(Mutex::new(None)),
                webdav_sync_lock: Arc::new(Mutex::new(())),
                webdav_worker: Mutex::new(None),
            };
        }
        let bind_addr = format!("0.0.0.0:{}", preferred_lan_sync_port());
        Self::start_with_bind_addr(
            db,
            &bind_addr,
            !mdns_disabled_by_env(),
            true,
            on_remote_applied,
        )
    }

    pub fn start_with_bind_addr(
        db: Arc<DidaDb>,
        bind_addr: &str,
        enable_mdns: bool,
        enable_webdav_loop: bool,
        on_remote_applied: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let host_name = default_host_name();
        let lan_server = try_start_lan(
            Arc::clone(&db),
            bind_addr,
            &host_name,
            enable_mdns,
            Arc::clone(&on_remote_applied),
        );
        let lan = Arc::new(Mutex::new(lan_server));
        let webdav_sync_lock = Arc::new(Mutex::new(()));

        let worker = if enable_webdav_loop {
            WebDavWorker::start(
                db,
                Arc::clone(&lan),
                Arc::clone(&webdav_sync_lock),
                on_remote_applied,
            )
        } else {
            None
        };

        Self {
            lan,
            webdav_sync_lock,
            webdav_worker: Mutex::new(worker),
        }
    }

    pub fn webdav_sync_lock(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.webdav_sync_lock)
    }

    pub fn webdav_sync_now(&self, db: &DidaDb) -> Result<WebDavSyncSummary, String> {
        run_webdav_serialized(&self.webdav_sync_lock, || {
            let cfg = WebDavConfigRepo::load(db).map_err(err_to_string)?;
            WebDavSyncAdapter::sync_now(db, &cfg).map_err(err_to_string)
        })
    }

    pub fn lan_port(&self) -> Option<u16> {
        self.lan
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(LanSyncServer::port))
    }

    pub fn status(&self, db: &DidaDb) -> Result<DesktopSyncStatus, String> {
        let vault_key = VaultCrypto::ensure_vault_key(db).map_err(err_to_string)?;
        let latest_seq = SyncEngine::latest_seq(db).map_err(err_to_string)?;
        let paired_devices = DeviceRegistry::list_devices(db, false).map_err(err_to_string)?;
        let webdav = WebDavConfigRepo::load_public(db).map_err(err_to_string)?;
        let lan = self
            .lan
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(LanSyncServer::status))
            .unwrap_or_else(disabled_lan_status);

        Ok(DesktopSyncStatus {
            device_id: db.device_id().to_string(),
            vault_fingerprint: vault_key.fingerprint(),
            latest_seq,
            lan,
            paired_devices,
            webdav,
        })
    }

    pub fn start_pairing(&self) -> Result<PairingSessionPublic, String> {
        let guard = self
            .lan
            .lock()
            .map_err(|_| "failed to lock LAN sync server".to_string())?;
        let server = guard
            .as_ref()
            .ok_or_else(|| "LAN sync server is not running".to_string())?;
        server.start_pairing().map_err(err_to_string)
    }

    pub fn cancel_pairing(&self) -> Result<(), String> {
        let guard = self
            .lan
            .lock()
            .map_err(|_| "failed to lock LAN sync server".to_string())?;
        if let Some(server) = guard.as_ref() {
            server.cancel_pairing();
        }
        Ok(())
    }

    pub fn revoke_device(&self, db: &DidaDb, device_id: &str) -> Result<bool, String> {
        let trimmed = device_id.trim();
        if trimmed.is_empty() {
            return Err("device_id cannot be empty".into());
        }
        let guard = self
            .lan
            .lock()
            .map_err(|_| "failed to lock LAN sync server".to_string())?;
        if let Some(server) = guard.as_ref() {
            server.revoke_device(trimmed).map_err(err_to_string)
        } else {
            DeviceRegistry::revoke_device(db, trimmed).map_err(err_to_string)
        }
    }

    pub fn on_vault_key_changed(&self) {
        if let Ok(guard) = self.lan.lock() {
            if let Some(server) = guard.as_ref() {
                server.kick_all_ws();
            }
        }
    }

    pub fn notify_local_change(&self) {
        notify_lan_handle(&self.lan);
    }

    pub fn sync_revocations_and_notify(&self) {
        if let Ok(guard) = self.lan.lock() {
            if let Some(server) = guard.as_ref() {
                server.sync_revocations_and_notify();
            }
        }
    }

    pub fn shutdown(&self) {
        let worker_opt = self.webdav_worker.lock().ok().and_then(|mut g| g.take());
        if let Some(mut worker) = worker_opt {
            worker.shutdown();
        }
        let lan_opt = self.lan.lock().ok().and_then(|mut g| g.take());
        if let Some(mut server) = lan_opt {
            server.shutdown();
        }
    }
}

impl Drop for SyncService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn err_to_string(err: DidaError) -> String {
    err.to_string()
}

fn notify_lan_handle(lan: &Mutex<Option<LanSyncServer>>) {
    if let Ok(guard) = lan.lock() {
        if let Some(server) = guard.as_ref() {
            server.notify_local_change();
        }
    }
}

fn preferred_lan_sync_port() -> u16 {
    match std::env::var("DIDA_LAN_SYNC_PORT") {
        Ok(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return DEFAULT_LAN_SYNC_PORT;
            }
            match trimmed.parse::<u16>() {
                Ok(port) => port,
                Err(_) => {
                    eprintln!(
                        "[dida-app] warning: invalid DIDA_LAN_SYNC_PORT '{trimmed}', using {DEFAULT_LAN_SYNC_PORT}"
                    );
                    DEFAULT_LAN_SYNC_PORT
                }
            }
        }
        Err(_) => DEFAULT_LAN_SYNC_PORT,
    }
}

fn mdns_disabled_by_env() -> bool {
    std::env::var("DIDA_DISABLE_MDNS")
        .ok()
        .map(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "YES"))
        .unwrap_or(false)
}

fn default_host_name() -> String {
    for key in ["COMPUTERNAME", "HOSTNAME"] {
        if let Some(val) = std::env::var(key)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return val;
        }
    }
    "DidaLike Desktop".to_string()
}

fn fallback_bind_addr(bind_addr: &str) -> Option<String> {
    if let Ok(addr) = bind_addr.parse::<SocketAddr>() {
        if addr.port() != 0 {
            return Some(SocketAddr::new(addr.ip(), 0).to_string());
        }
        return None;
    }
    let (host, port) = bind_addr.rsplit_once(':')?;
    if port.trim() == "0" {
        None
    } else {
        Some(format!("{host}:0"))
    }
}

fn try_start_lan(
    db: Arc<DidaDb>,
    bind_addr: &str,
    host_name: &str,
    enable_mdns: bool,
    on_remote_applied: Arc<dyn Fn() + Send + Sync>,
) -> Option<LanSyncServer> {
    let config = LanSyncServerConfig {
        bind_addr: bind_addr.to_string(),
        host_name: host_name.to_string(),
        enable_mdns,
    };
    match LanSyncServer::start(Arc::clone(&db), config, Arc::clone(&on_remote_applied)) {
        Ok(server) => Some(server),
        Err(err) => {
            eprintln!(
                "[dida-app] warning: failed to bind LAN sync server on {bind_addr}: {err}"
            );
            let fallback = fallback_bind_addr(bind_addr)?;
            let fallback_config = LanSyncServerConfig {
                bind_addr: fallback.clone(),
                host_name: host_name.to_string(),
                enable_mdns,
            };
            match LanSyncServer::start(db, fallback_config, on_remote_applied) {
                Ok(server) => Some(server),
                Err(fallback_err) => {
                    eprintln!(
                        "[dida-app] warning: failed to bind LAN sync server fallback {fallback}: {fallback_err}"
                    );
                    None
                }
            }
        }
    }
}

fn disabled_lan_status() -> LanSyncStatus {
    LanSyncStatus {
        running: false,
        port: 0,
        host_addresses: Vec::new(),
        mdns_service: MDNS_SERVICE_TYPE.to_string(),
        mdns_active: false,
        connected_ws_devices: Vec::new(),
        active_pairing: None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use dida_core::{
        CreateTaskInput, DidaError, LanSyncClient, TaskFilter, TaskRepo, WebDavConfigRepo,
    };

    use super::*;

    #[test]
    fn sync_service_starts_lan_server_broadcasts_local_changes_and_shuts_down_cleanly() {
        let host_db = Arc::new(DidaDb::open_in_memory().unwrap());
        let client_db = Arc::new(DidaDb::open_in_memory().unwrap());
        let remote_applied_count = Arc::new(AtomicUsize::new(0));
        let host_cb = Arc::clone(&remote_applied_count);

        let service = SyncService::start_with_bind_addr(
            Arc::clone(&host_db),
            "127.0.0.1:0",
            false,
            false,
            Arc::new(move || {
                host_cb.fetch_add(1, Ordering::SeqCst);
            }),
        );

        let port = service
            .lan_port()
            .expect("LAN server must bind an ephemeral loopback port");
        let host_addr = format!("127.0.0.1:{port}");

        let pairing = service.start_pairing().expect("start_pairing must succeed");
        assert_eq!(pairing.port, port);

        let paired = LanSyncClient::pair_with_host(
            &client_db,
            &host_addr,
            &pairing.code_6,
            None,
            "Test Phone",
            "android",
        )
        .expect("pair_with_host must succeed");

        let client_applied = Arc::new(AtomicUsize::new(0));
        let client_cb = Arc::clone(&client_applied);
        let mut ws = LanSyncClient::connect_ws(
            Arc::clone(&client_db),
            &host_addr,
            &paired.device_token,
            Arc::new(move || {
                client_cb.fetch_add(1, Ordering::SeqCst);
            }),
        )
        .expect("connect_ws must succeed");

        // Wait briefly for server WS hub registration.
        let reg_deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < reg_deadline {
            if service
                .status(&host_db)
                .unwrap()
                .lan
                .connected_ws_devices
                .iter()
                .any(|id| id == client_db.device_id())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }

        let created = TaskRepo::create(&host_db, CreateTaskInput::title("LAN Live Push Task"))
            .expect("create task on host");
        service.notify_local_change();

        let deadline = Instant::now() + Duration::from_secs(1);
        let mut received = false;
        while Instant::now() < deadline {
            if client_applied.load(Ordering::SeqCst) > 0 {
                let tasks = TaskRepo::list(&client_db, TaskFilter::all()).unwrap();
                if tasks.iter().any(|t| t.id == created.id && t.title == "LAN Live Push Task") {
                    received = true;
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(received, "WS client must receive live pushed task within 1s");

        // Revoking the device disconnects WS and blocks further HTTP sync.
        assert!(service
            .revoke_device(&host_db, client_db.device_id())
            .expect("revoke_device must succeed"));

        let kick_deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < kick_deadline && ws.is_connected() {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !ws.is_connected(),
            "revoked device WebSocket must be disconnected"
        );
        ws.close();

        let sync_err = LanSyncClient::sync_once(&client_db, &host_addr, &paired.device_token)
            .expect_err("revoked device HTTP sync must fail");
        assert!(
            matches!(sync_err, DidaError::Unauthorized(_)),
            "expected Unauthorized error after revoke, got {sync_err:?}"
        );

        service.shutdown();
        let final_status = service.status(&host_db).expect("status after shutdown");
        assert!(!final_status.lan.running);
        assert_eq!(remote_applied_count.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn webdav_config_input_preserves_existing_password_when_omitted_on_update() {
        let db = DidaDb::open_in_memory().unwrap();
        let initial = WebDavConfig {
            enabled: true,
            base_url: "https://dav.jianguoyun.com/dav".into(),
            username: "user@example.com".into(),
            password: "initial-secret".into(),
            remote_root: "/DidaLike/sync".into(),
            auto_sync_interval_sec: 300,
        };
        WebDavConfigRepo::save(&db, &initial).unwrap();
        let existing = WebDavConfigRepo::load(&db).unwrap();

        let keep_none = resolve_webdav_config(
            &existing,
            &WebDavConfigInput {
                enabled: true,
                base_url: "https://dav.jianguoyun.com/dav".into(),
                username: "updated@example.com".into(),
                password: None,
                clear_password: false,
                remote_root: "/DidaLike/v2".into(),
                auto_sync_interval_sec: 120,
            },
        )
        .unwrap();
        assert_eq!(keep_none.password, "initial-secret");
        assert_eq!(keep_none.username, "updated@example.com");

        let keep_empty = resolve_webdav_config(
            &existing,
            &WebDavConfigInput {
                enabled: true,
                base_url: "https://dav.jianguoyun.com/dav".into(),
                username: "user@example.com".into(),
                password: Some(String::new()),
                clear_password: false,
                remote_root: "/DidaLike/sync".into(),
                auto_sync_interval_sec: 300,
            },
        )
        .unwrap();
        assert_eq!(keep_empty.password, "initial-secret");

        let replaced = resolve_webdav_config(
            &existing,
            &WebDavConfigInput {
                enabled: true,
                base_url: "https://dav.jianguoyun.com/dav".into(),
                username: "user@example.com".into(),
                password: Some("new-secret".into()),
                clear_password: false,
                remote_root: "/DidaLike/sync".into(),
                auto_sync_interval_sec: 300,
            },
        )
        .unwrap();
        assert_eq!(replaced.password, "new-secret");

        let cleared = resolve_webdav_config(
            &existing,
            &WebDavConfigInput {
                enabled: false,
                base_url: "https://dav.jianguoyun.com/dav".into(),
                username: "user@example.com".into(),
                password: None,
                clear_password: true,
                remote_root: "/DidaLike/sync".into(),
                auto_sync_interval_sec: 300,
            },
        )
        .unwrap();
        assert_eq!(cleared.password, "");

        let conflict = resolve_webdav_config(
            &existing,
            &WebDavConfigInput {
                enabled: true,
                base_url: "https://dav.jianguoyun.com/dav".into(),
                username: "user@example.com".into(),
                password: Some("abc".into()),
                clear_password: true,
                remote_root: "/DidaLike/sync".into(),
                auto_sync_interval_sec: 300,
            },
        );
        assert!(
            conflict.is_err(),
            "clear_password=true with non-empty password must be rejected"
        );
    }

    #[test]
    fn sync_service_disabled_daemons_mode_stays_idle_and_reports_status_safely() {
        let db = Arc::new(DidaDb::open_in_memory().unwrap());
        let service = SyncService::start(Arc::clone(&db), Arc::new(|| {}), false);

        assert_eq!(service.lan_port(), None);
        let status = service
            .status(&db)
            .expect("status must succeed when daemons are disabled");
        assert!(!status.lan.running);
        assert_eq!(status.device_id, db.device_id());
        assert!(!status.vault_fingerprint.is_empty());
        assert!(
            service.start_pairing().is_err(),
            "start_pairing must return Err when LAN server is disabled"
        );
    }

    #[test]
    fn sync_service_falls_back_to_ephemeral_port_when_preferred_port_is_busy() {
        let blocker = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let busy_port = blocker.local_addr().unwrap().port();
        let busy_addr = format!("127.0.0.1:{busy_port}");

        let db = Arc::new(DidaDb::open_in_memory().unwrap());
        let service = SyncService::start_with_bind_addr(
            Arc::clone(&db),
            &busy_addr,
            false,
            false,
            Arc::new(|| {}),
        );

        let bound_port = service
            .lan_port()
            .expect("LAN server must fall back to ephemeral port when preferred port is busy");
        assert_ne!(bound_port, busy_port);
        assert!(service.status(&db).unwrap().lan.running);
        service.shutdown();
        drop(blocker);
    }

    #[test]
    fn webdav_sync_lock_serializes_concurrent_runs_and_skips_worker_tick_when_held() {
        let db = Arc::new(DidaDb::open_in_memory().unwrap());
        let service = SyncService::start_with_bind_addr(
            Arc::clone(&db),
            "127.0.0.1:0",
            false,
            true,
            Arc::new(|| {}),
        );

        // When a manual sync holds webdav_sync_lock, worker try_lock skips the tick.
        let held = service.webdav_sync_lock.lock().unwrap();
        let skipped = try_run_webdav_tick(&service.webdav_sync_lock, || 42usize);
        assert_eq!(skipped, None);
        drop(held);

        let ran = try_run_webdav_tick(&service.webdav_sync_lock, || 42usize);
        assert_eq!(ran, Some(42));

        // Concurrent serialized runs must never overlap (max_active == 1).
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let total_runs = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..2 {
            let lock = Arc::clone(&service.webdav_sync_lock);
            let active = Arc::clone(&active);
            let max_active = Arc::clone(&max_active);
            let total_runs = Arc::clone(&total_runs);
            handles.push(thread::spawn(move || {
                run_webdav_serialized(&lock, || {
                    let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_active.fetch_max(current, Ordering::SeqCst);
                    thread::sleep(Duration::from_millis(40));
                    total_runs.fetch_add(1, Ordering::SeqCst);
                    active.fetch_sub(1, Ordering::SeqCst);
                });
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        assert_eq!(total_runs.load(Ordering::SeqCst), 2);
        assert_eq!(max_active.load(Ordering::SeqCst), 1);

        let shutdown_start = Instant::now();
        service.shutdown();
        assert!(
            shutdown_start.elapsed() < Duration::from_secs(1),
            "WebDAV worker shutdown must return promptly"
        );
        assert!(!service.status(&db).unwrap().lan.running);
    }
}

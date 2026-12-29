pub mod crypto;
pub mod engine;
pub mod lan_client;
pub mod lan_server;
pub mod mdns;
pub mod pairing;
pub mod webdav;

pub use crypto::{
    constant_time_eq, generate_random_hex, hash_token_sha256, EncryptedEnvelope, VaultCrypto,
    VaultKey, SYNC_VAULT_KEY_META_KEY,
};
pub use engine::{SyncApplyReport, SyncEngine, SyncOpRecord};
pub use lan_client::{
    LanClientConfig, LanClientConfigRepo, LanSyncClient, LanSyncSummary, LanWsClientHandle,
    PairedHostResult, LAN_CLIENT_CONFIG_META_KEY, LAN_EXCLUDED_SEQS_META_KEY,
};
pub use lan_server::{
    LanSyncServer, LanSyncServerConfig, LanSyncStatus, SyncExchangeRequest, SyncExchangeResponse,
    SyncInfoResponse, WsClientMessage, WsServerMessage, DEFAULT_EXCHANGE_LIMIT, EXCHANGE_AAD,
    SYNC_PROTOCOL_VERSION, WS_AAD,
};
pub use mdns::{discover_lan_hosts, local_ipv4_addresses, DiscoveredHost, MdnsAdvertiser, MDNS_SERVICE_TYPE};
pub use pairing::{
    derive_pairing_key, pair_resp_aad, DeviceRegistry, PairedDevice, PairingBundle,
    PairingManager, PairingRedeemInner, PairingRedeemRequest, PairingRedeemResponse,
    PairingSessionPublic, DEFAULT_PAIRING_TTL_MS, MAX_PAIRING_ATTEMPTS, PAIR_AAD, PAIR_REQ_AAD,
    PAIR_RESP_AAD_PREFIX,
};
pub use webdav::{
    parse_propfind_xml, HttpWebDavTransport, WebDavConfig, WebDavConfigRepo, WebDavEntry,
    WebDavGetResult, WebDavPublicConfig, WebDavPutOutcome, WebDavSyncAdapter, WebDavSyncSummary,
    WebDavTransport, DEFAULT_WEBDAV_REMOTE_ROOT, DEFAULT_WEBDAV_SYNC_INTERVAL_SEC,
    WEBDAV_CONFIG_META_KEY, WEBDAV_EXCLUDED_SEQS_META_KEY, WEBDAV_INGESTED_CHUNKS_META_KEY,
};

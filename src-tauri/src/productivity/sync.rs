//! On-demand encrypted snapshots. No background network activity or stored credentials.
use super::{
    metadata::{ItemMetadata, Tag},
    security,
};
use crate::storage::repository::{ClipboardItem, ClipboardRepository};
use anyhow::{ensure, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
    time::Duration,
};
pub const MAX_PACKET: usize = 16 * 1024 * 1024;
#[derive(Clone, Serialize, Deserialize)]
pub struct SyncRecord {
    pub item: ClipboardItem,
    pub metadata: ItemMetadata,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Tombstone {
    pub id: String,
    pub modified_at: i64,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Packet {
    pub version: u8,
    pub device: String,
    pub records: Vec<SyncRecord>,
    pub tombstones: Vec<Tombstone>,
}
#[derive(Default, Serialize)]
pub struct SyncReport {
    pub imported: usize,
    pub deleted: usize,
    pub skipped: usize,
    pub failed: usize,
}
#[derive(Default)]
pub struct SyncBatch { pub packets: Vec<Packet>, pub rejected: usize }
fn receive_snapshot(batch: &mut SyncBatch, bytes: &[u8], pass: &str, own_device: &str) {
    match std::str::from_utf8(bytes).map_err(anyhow::Error::from).and_then(|body| decode(body, pass)) {
        Ok(packet) if packet.device != own_device => batch.packets.push(packet),
        Ok(_) => {},
        Err(_) => batch.rejected += 1,
    }
}
pub fn device_id(root: &Path) -> Result<String> {
    let path = root.join("device-id");
    if let Ok(id) = std::fs::read_to_string(&path) {
        uuid::Uuid::parse_str(id.trim())?;
        return Ok(id.trim().into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    std::fs::write(path, &id)?;
    Ok(id)
}
impl ClipboardRepository {
    pub fn sync_packet(&self, device: String) -> Result<Packet> {
        let mut records = vec![];
        for item in self.list_items_for_backup(10000)? {
            let meta = self.metadata(&item.id)?;
            if !meta.encrypted
                && !meta.tags.iter().any(|tag| tag.sensitive)
                && matches!(item.item_type.as_str(), "text" | "html")
            {
                records.push(SyncRecord {
                    item,
                    metadata: meta,
                });
            }
        }
        let mut stmt = self
            .conn
            .prepare("SELECT id,modified_at FROM sync_tombstones")?;
        let tombstones = stmt
            .query_map([], |r| {
                Ok(Tombstone {
                    id: r.get(0)?,
                    modified_at: r.get(1)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        let packet = Packet {
            version: 1,
            device,
            records,
            tombstones,
        };
        ensure!(
            serde_json::to_vec(&packet)?.len() <= MAX_PACKET / 2,
            "同步数据超过 8 MiB，请先减少历史或使用 ZIP 备份"
        );
        Ok(packet)
    }
    pub fn merge_packet(&self, packet: Packet) -> Result<SyncReport> {
        ensure!(
            packet.version == 1
                && packet.records.len() <= 10000
                && packet.tombstones.len() <= 100000,
            "无效同步数据"
        );
        uuid::Uuid::parse_str(&packet.device)?;
        let latest_allowed = chrono::Utc::now().timestamp_micros().saturating_add(5 * 60 * 1_000_000);
        ensure!(packet.tombstones.iter().all(|t| !t.id.is_empty() && t.id.len() <= 200 && t.modified_at > 0 && t.modified_at <= latest_allowed), "无效或未来时间的删除记录");
        for record in &packet.records {
            let i = &record.item;
            ensure!(
                matches!(i.item_type.as_str(), "text" | "html")
                    && i.content_path.is_none()
                    && !record.metadata.encrypted,
                "同步仅接受未加密文本和 HTML"
            );
            ensure!(
                i.id.len() <= 200
                    && i.preview.len() <= 1_000_000
                    && i.content.as_ref().map_or(0, String::len) <= 8_000_000
                    && record.metadata.note.len() <= 65536
                    && record.metadata.tags.len() <= 100,
                "同步条目超出限制"
            );
            ensure!(
                record.metadata.item_id == i.id
                    && !i.id.is_empty() && i.updated_at > 0 && i.updated_at <= latest_allowed
                    && record.metadata.modified_at >= 0 && record.metadata.modified_at <= latest_allowed,
                "同步元数据无效"
            );
        }
        let tx = self.conn.unchecked_transaction()?;
        let sensitive_names: std::collections::HashSet<_> = self.tags()?.into_iter()
            .filter(|tag| tag.sensitive).map(|tag| tag.name).collect();
        let mut report = SyncReport::default();
        for tombstone in packet.tombstones {
            ensure!(
                tombstone.id.len() <= 200 && tombstone.modified_at > 0,
                "无效删除记录"
            );
            tx.execute("INSERT INTO sync_tombstones VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET modified_at=max(modified_at,excluded.modified_at)",params![tombstone.id,tombstone.modified_at])?;
            let local_meta = self.metadata(&tombstone.id)?;
            if !local_meta.encrypted && !local_meta.tags.iter().any(|tag| tag.sensitive) {
                report.deleted+=tx.execute("UPDATE clipboard_items SET deleted_at=?2 WHERE id=?1 AND deleted_at IS NULL AND max(updated_at,COALESCE((SELECT modified_at FROM item_metadata WHERE item_id=?1),0))<=?2",params![tombstone.id,tombstone.modified_at])?;
                tx.execute("DELETE FROM clipboard_items_fts WHERE rowid IN (SELECT rowid FROM clipboard_items WHERE id=?1 AND deleted_at IS NOT NULL)",[&tombstone.id])?;
            }
        }
        for record in packet.records {
            let mut i = record.item;
            // Do not trust a remote hash to collide with unrelated local records.
            let draft = crate::clipboard::types::ClipboardItemDraft {item_type: if i.item_type == "html" {crate::clipboard::types::ClipboardItemType::Html} else {crate::clipboard::types::ClipboardItemType::Text}, content: i.content.clone(), content_path: None, content_hash: None, preview: String::new(), source_app: None, size_bytes: 0};
            i.hash = draft.stable_hash();
            let meta = record.metadata;
            let old_meta = self.metadata(&i.id)?;
            // Older clients may publish decrypted records with sensitive tags. Skip the
            // entire record before writing any plaintext or changing local protection.
            if old_meta.encrypted || old_meta.tags.iter().any(|tag| tag.sensitive)
                || meta.tags.iter().any(|tag| tag.sensitive || sensitive_names.contains(&tag.name))
            {
                report.skipped += 1;
                continue;
            }
            let version = i.updated_at.max(meta.modified_at);
            let tomb: Option<i64> = tx
                .query_row(
                    "SELECT modified_at FROM sync_tombstones WHERE id=?1",
                    [&i.id],
                    |r| r.get(0),
                )
                .optional()?;
            if tomb.is_some_and(|t| t >= version) {
                report.skipped += 1;
                continue;
            }
            let old = self.get_item(&i.id)?;
            if let Some(old) = old {
                let old_version = old.updated_at.max(old_meta.modified_at);
                // Equal timestamps use a deterministic lexicographic representation.
                let winner = version > old_version
                    || (version == old_version
                        && serde_json::to_string(&(i.content.as_ref(), &meta.note))?
                            > serde_json::to_string(&(old.content.as_ref(), &old_meta.note))?);
                if !winner {
                    report.skipped += 1;
                    continue;
                }
            }
            let duplicate:Option<String>=tx.query_row("SELECT id FROM clipboard_items WHERE hash=?1 AND deleted_at IS NULL AND id<>?2",params![i.hash,i.id],|r|r.get(0)).optional()?;
            if duplicate.is_some() {
                report.skipped += 1;
                continue;
            }
            tx.execute("INSERT INTO clipboard_items(id,hash,item_type,content,preview,source_app,favorite,pinned,size_bytes,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11) ON CONFLICT(id) DO UPDATE SET hash=excluded.hash,item_type=excluded.item_type,content=excluded.content,preview=excluded.preview,source_app=excluded.source_app,favorite=excluded.favorite,pinned=excluded.pinned,size_bytes=excluded.size_bytes,updated_at=excluded.updated_at,deleted_at=NULL",params![i.id,i.hash,i.item_type,i.content,i.preview,i.source_app,i.favorite,i.pinned,i.size_bytes,i.created_at,i.updated_at])?;
            tx.execute("INSERT INTO item_metadata(item_id,note,ocr,modified_at) VALUES(?1,?2,?3,?4) ON CONFLICT(item_id) DO UPDATE SET note=excluded.note,ocr=excluded.ocr,modified_at=excluded.modified_at",params![i.id,meta.note,meta.ocr,meta.modified_at])?;
            tx.execute("DELETE FROM item_tags WHERE item_id=?1", [&i.id])?;
            for tag in meta.tags {
                let tags = self.tags()?;
                let matched = tags
                    .iter()
                    .find(|t| t.name == tag.name)
                    .map(|t| t.id.clone())
                    .unwrap_or_else(|| {
                        if tags.iter().any(|t| t.id == tag.id) {
                            uuid::Uuid::new_v4().to_string()
                        } else {
                            tag.id.clone()
                        }
                    });
                if !tags.iter().any(|t| t.id == matched) {
                    self.save_tag(Tag {
                        id: matched.clone(),
                        ..tag
                    })?;
                }
                tx.execute(
                    "INSERT OR IGNORE INTO item_tags VALUES(?1,?2)",
                    params![i.id, matched],
                )?;
            }
            tx.execute("DELETE FROM clipboard_items_fts WHERE rowid=(SELECT rowid FROM clipboard_items WHERE id=?1)",[&i.id])?;
            tx.execute("INSERT INTO clipboard_items_fts(rowid,id,preview,content) SELECT rowid,id,preview,content FROM clipboard_items WHERE id=?1",[&i.id])?;
            report.imported += 1;
        }
        tx.commit()?;
        Ok(report)
    }
}
fn sync_key(pass: &str, salt: &[u8]) -> Result<zeroize::Zeroizing<[u8; 32]>> {
    ensure!(
        pass.chars().count() >= 10 && pass.len() <= 1024,
        "同步口令至少 10 字符"
    );
    let mut context = b"super-clipboard/sync/v2/".to_vec();
    context.extend_from_slice(salt);
    Ok(security::derive(pass, &context))
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncEnvelope { version: u8, salt: String, payload: String }
pub fn encode(packet: &Packet, pass: &str) -> Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    use base64::Engine;
    let mut salt = [0u8; 16];
    SystemRandom::new().fill(&mut salt).map_err(|_|anyhow::anyhow!("随机源不可用"))?;
    let bytes = zeroize::Zeroizing::new(serde_json::to_vec(packet)?);
    ensure!(bytes.len() <= MAX_PACKET / 2, "同步数据超过 8 MiB");
    let payload = security::seal(&*sync_key(pass, &salt)?, &bytes, b"sync/v2")?;
    Ok(serde_json::to_string(&SyncEnvelope {version: 2, salt: base64::engine::general_purpose::STANDARD.encode(salt), payload})?)
}
pub fn decode(payload: &str, pass: &str) -> Result<Packet> {
    use base64::Engine;
    ensure!(payload.len() <= MAX_PACKET, "同步消息过大");
    let envelope: SyncEnvelope = serde_json::from_str(payload).map_err(|_|anyhow::anyhow!("同步格式已升级，请升级双方应用"))?;
    ensure!(envelope.version == 2 && envelope.salt.len() <= 24, "无效同步封装版本或盐");
    let salt = base64::engine::general_purpose::STANDARD.decode(&envelope.salt)?;
    ensure!(salt.len() == 16, "无效同步盐长度");
    let bytes = zeroize::Zeroizing::new(security::open(&*sync_key(pass, &salt)?, &envelope.payload, b"sync/v2")?);
    ensure!(bytes.len() <= MAX_PACKET / 2, "解密同步数据超过 8 MiB");
    Ok(serde_json::from_slice(&bytes)?)
}

#[derive(Deserialize)]
pub struct SyncRequest {
    pub transport: String,
    pub endpoint: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub passphrase: String,
    pub topic: Option<String>,
}
pub fn webdav(request: &SyncRequest, packet: &Packet) -> Result<SyncBatch> {
    let mut base = reqwest::Url::parse(&request.endpoint)?;
    ensure!(
        base.scheme() == "https"
            && base.host_str().is_some()
            && base.username().is_empty() && base.password().is_none()
            && base.query().is_none()
            && base.fragment().is_none(),
        "WebDAV 必须使用 HTTPS 目录地址，凭据请单独填写"
    );
    if !base.path().ends_with('/') {
        base.set_path(&format!("{}/", base.path()));
    }
    let client = reqwest::blocking::Client::builder()
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let auth = |builder: reqwest::blocking::RequestBuilder| {
        if let Some(user) = &request.username {
            builder.basic_auth(user, request.password.as_ref())
        } else {
            builder
        }
    };
    let payload = encode(packet, &request.passphrase)?;
    let destination = base.join(&format!("{}.scx", packet.device))?;
    let mut uploaded = false;
    for attempt in 0..3 {
        match auth(client.put(destination.clone()))
            .body(payload.clone())
            .send()
            .and_then(|r| r.error_for_status())
        {
            Ok(_) => {
                uploaded = true;
                break;
            }
            Err(e) => {
                if attempt == 2 {
                    return Err(e.into());
                }
                std::thread::sleep(Duration::from_millis(150 * (attempt + 1)));
            }
        }
    }
    ensure!(uploaded, "上传失败");
    let response=auth(client.request(reqwest::Method::from_bytes(b"PROPFIND")?,base.clone())).header("Depth","1").body("<?xml version=\"1.0\"?><d:propfind xmlns:d=\"DAV:\"><d:prop><d:resourcetype/></d:prop></d:propfind>").send()?.error_for_status()?;
    let mut bytes = vec![];
    response.take(1_000_001).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1_000_000, "WebDAV 目录列表过大");
    let mut reader = quick_xml::Reader::from_reader(bytes.as_slice());
    reader.config_mut().trim_text(true);
    let mut in_href = false;
    let mut hrefs = vec![];
    loop {
        match reader.read_event()? {
            quick_xml::events::Event::Start(e) => {
                in_href = e.local_name().as_ref() == b"href";
            }
            quick_xml::events::Event::Text(e) if in_href => {
                hrefs.push(quick_xml::escape::unescape(&e.decode()?)?.into_owned());
            }
            quick_xml::events::Event::End(_) => in_href = false,
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
    }
    ensure!(hrefs.len() <= 100, "同步设备最多 100 个");
    let mut batch = SyncBatch::default();
    let started = std::time::Instant::now();
    let mut received = 0usize;
    for href in hrefs {
        let url = match base.join(&href) { Ok(url) => url, Err(_) => {batch.rejected += 1; continue;} };
        if url.origin() != base.origin()
            || !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some()
            || !url.path().starts_with(base.path())
            || !url.path().ends_with(".scx")
            || url == destination
        {
            continue;
        }
        ensure!(started.elapsed() < Duration::from_secs(60), "WebDAV 同步时间上限已到达");
        let response = match auth(client.get(url)).send().and_then(|r|r.error_for_status()) {
            Ok(response) => response,
            Err(_) => {batch.rejected += 1; continue;}
        };
        let mut body = Vec::new();
        let read_result = response
            .take((MAX_PACKET + 1) as u64)
            .read_to_end(&mut body);
        received = received.saturating_add(body.len());
        ensure!(received <= 64 * 1024 * 1024, "WebDAV 累计接收超过 64 MiB");
        if read_result.is_err() {batch.rejected += 1; continue;}
        receive_snapshot(&mut batch, &body, &request.passphrase, &packet.device);
    }
    Ok(batch)
}
pub fn mqtt(request: &SyncRequest, packet: &Packet) -> Result<SyncBatch> {
    use rumqttc::{Client, Event, MqttOptions, Packet as MqttPacket, QoS};
    let url = reqwest::Url::parse(&request.endpoint)?;
    ensure!(
        url.scheme() == "mqtts" && url.host_str().is_some() && url.username().is_empty() && url.password().is_none()
            && matches!(url.path(), "" | "/") && url.query().is_none() && url.fragment().is_none(),
        "MQTT 必须使用 TLS 地址 mqtts://主机:8883，凭据请单独填写"
    );
    let topic = request.topic.as_deref().unwrap_or("super-clipboard");
    ensure!(
        !topic.is_empty() && !topic.contains(['+', '#']) && topic.len() <= 100,
        "无效主题"
    );
    let mut options = MqttOptions::new(
        format!("sc-{}", packet.device),
        url.host_str()
            .ok_or_else(|| anyhow::anyhow!("缺少 MQTT 主机"))?,
        url.port().unwrap_or(8883),
    );
    options
        .set_transport(rumqttc::Transport::tls_with_config(rumqttc::tokio_native_tls::native_tls::TlsConnector::builder()
            .min_protocol_version(Some(rumqttc::tokio_native_tls::native_tls::Protocol::Tlsv12)).build()?.into()))
        .set_keep_alive(Duration::from_secs(10))
        .set_max_packet_size(MAX_PACKET, MAX_PACKET);
    if let Some(user) = &request.username {
        options.set_credentials(user, request.password.as_deref().unwrap_or(""));
    }
    let (client, mut connection) = Client::new(options, 8);
    client.subscribe(format!("{topic}/+"), QoS::AtLeastOnce)?;
    client.publish(
        format!("{topic}/{}", packet.device),
        QoS::AtLeastOnce,
        true,
        encode(packet, &request.passphrase)?,
    )?;
    let started = std::time::Instant::now();
    let mut batch = SyncBatch::default();
    let mut acknowledged = false;
    while started.elapsed() < Duration::from_secs(5) {
        match connection.recv_timeout(Duration::from_millis(400)) {
            Ok(Ok(Event::Incoming(MqttPacket::Publish(p)))) => {
                ensure!(batch.packets.len() + batch.rejected < 100, "同步设备过多");
                receive_snapshot(&mut batch, &p.payload, &request.passphrase, &packet.device);
            }
            Ok(Ok(Event::Incoming(MqttPacket::PubAck(_)))) => acknowledged = true,
            Ok(Err(e)) => return Err(e.into()),
            _ => {}
        }
    }
    ensure!(acknowledged, "MQTT 发布未确认，请重试");
    let _ = client.disconnect();
    Ok(batch)
}
#[derive(Serialize)]
pub struct LanOffer {
    pub address: String,
    pub expires_seconds: u64,
}
fn lan_auth_token(secret: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    digest.update(b"super-clipboard/lan-auth/v1/");
    digest.update(secret.as_bytes());
    format!("{:x}", digest.finalize())
}
fn request_headers(stream: &mut std::net::TcpStream) -> Result<String> {
    let started = std::time::Instant::now();
    let mut bytes = vec![];
    let mut buffer = [0u8; 512];
    while bytes.len() < 4096 && !bytes.ends_with(b"\r\n\r\n") {
        let remaining = Duration::from_secs(2)
            .checked_sub(started.elapsed())
            .ok_or_else(|| anyhow::anyhow!("请求超时"))?;
        stream.set_read_timeout(Some(remaining))?;
        let n = stream.read(&mut buffer)?;
        ensure!(n > 0, "请求不完整");
        bytes.extend_from_slice(&buffer[..n]);
    }
    ensure!(
        bytes.len() <= 4096 && bytes.ends_with(b"\r\n\r\n"),
        "请求头过大或不完整"
    );
    Ok(String::from_utf8(bytes)?)
}
pub fn lan_offer(packet: Packet) -> Result<LanOffer> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut secret = [0u8; 32];
    SystemRandom::new()
        .fill(&mut secret)
        .map_err(|_| anyhow::anyhow!("随机源不可用"))?;
    let pass = secret
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let payload = encode(&packet, &pass)?;
    let token = lan_auth_token(&pass);
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let socket = std::net::UdpSocket::bind("0.0.0.0:0")?;
    socket.connect("192.0.2.1:9")?;
    let host = socket.local_addr()?.ip();
    let address = format!("http://{host}:{port}/clipboard#{pass}");
    std::thread::spawn(move || {
        let expires = std::time::Instant::now();
        while expires.elapsed() < Duration::from_secs(120) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
                    if let Ok(req) = request_headers(&mut stream) {
                        let authenticated = req
                            .lines()
                            .skip(1)
                            .filter_map(|line| line.split_once(':'))
                            .any(|(name, value)| {
                                name.eq_ignore_ascii_case("authorization")
                                    && value.trim() == format!("Bearer {token}")
                            });
                        if req.starts_with("GET /clipboard HTTP/") && authenticated {
                            let header=format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",payload.len());
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(payload.as_bytes());
                            break;
                        } else {
                            let _ = stream
                                .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(_) => break,
            }
        }
    });
    Ok(LanOffer {
        address,
        expires_seconds: 120,
    })
}
pub fn lan_receive(address: &str) -> Result<Packet> {
    let mut url = reqwest::Url::parse(address)?;
    ensure!(
        url.scheme() == "http" && url.path() == "/clipboard" && url.query().is_none(),
        "无效局域网地址"
    );
    let secret = url
        .fragment()
        .ok_or_else(|| anyhow::anyhow!("缺少传输密钥"))?
        .to_string();
    ensure!(
        secret.len() == 64 && secret.bytes().all(|b| b.is_ascii_hexdigit()),
        "无效传输密钥"
    );
    let host = url.host_str().ok_or_else(|| anyhow::anyhow!("缺少主机"))?;
    let ip: std::net::Ipv4Addr = host.parse()?;
    ensure!(
        ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        "局域网传输仅支持本地 IPv4 地址"
    );
    url.set_fragment(None);
    let response = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()?
        .get(url)
        .bearer_auth(lan_auth_token(&secret))
        .send()?
        .error_for_status()?;
    let mut payload = String::new();
    response
        .take((MAX_PACKET + 1) as u64)
        .read_to_string(&mut payload)?;
    decode(&payload, &secret)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_sync_bad_snapshots_do_not_block_healthy_peers() {
        let packet = Packet {version: 1, device: uuid::Uuid::new_v4().to_string(), records: vec![], tombstones: vec![]};
        let own = uuid::Uuid::new_v4().to_string();
        let encoded = encode(&packet, "long password").unwrap();
        let mut batch = SyncBatch::default();
        receive_snapshot(&mut batch, &[0xff], "long password", &own);
        receive_snapshot(&mut batch, b"corrupt snapshot", "long password", &own);
        receive_snapshot(&mut batch, encoded.as_bytes(), "long password", &own);
        assert_eq!(batch.rejected, 2);
        assert_eq!(batch.packets.len(), 1);
        assert_eq!(batch.packets[0].device, packet.device);
        receive_snapshot(&mut batch, encoded.as_bytes(), "long password", &packet.device);
        assert_eq!(batch.packets.len(), 1);
    }

    #[test]
    fn security_sync_rejects_tampered_salt_version_and_legacy_envelopes() {
        let packet = Packet {version: 1, device: uuid::Uuid::new_v4().to_string(), records: vec![], tombstones: vec![]};
        let payload = encode(&packet, "long password").unwrap();
        let mut envelope: serde_json::Value = serde_json::from_str(&payload).unwrap();
        envelope["salt"] = serde_json::json!("AAAAAAAAAAAAAAAAAAAAAA==");
        assert!(decode(&envelope.to_string(), "long password").is_err());
        envelope = serde_json::from_str(&payload).unwrap();
        envelope["version"] = serde_json::json!(1);
        assert!(decode(&envelope.to_string(), "long password").is_err());
        assert!(decode(envelope["payload"].as_str().unwrap(), "long password").is_err());
        envelope = serde_json::from_str(&payload).unwrap();
        envelope["payload"] = serde_json::json!("corrupt ciphertext");
        assert!(decode(&envelope.to_string(), "long password").is_err());
    }

    #[test]
    fn security_sync_recomputes_remote_hash_and_rejects_future_deletions_atomically() {
        let a = repository(); let b = repository();
        let remote = item(&a, "remote content");
        let local = item(&b, "unrelated local content");
        let mut packet = a.sync_packet(uuid::Uuid::new_v4().to_string()).unwrap();
        packet.records[0].item.hash = local.hash.clone();
        assert_eq!(b.merge_packet(packet.clone()).unwrap().imported, 1);
        assert_eq!(b.get_item(&remote.id).unwrap().unwrap().hash, remote.hash);
        assert_eq!(b.get_item(&local.id).unwrap().unwrap().content, local.content);
        let now = chrono::Utc::now().timestamp_micros();
        packet.tombstones = vec![Tombstone {id: remote.id.clone(), modified_at: now}, Tombstone {id: local.id.clone(), modified_at: now + 10 * 60 * 1_000_000}];
        assert!(b.merge_packet(packet).is_err());
        assert!(b.get_item(&remote.id).unwrap().is_some() && b.get_item(&local.id).unwrap().is_some());
        assert!(b.sync_packet(uuid::Uuid::new_v4().to_string()).unwrap().tombstones.is_empty());
    }

    #[test]
    fn security_plaintext_transports_are_rejected_before_connecting() {
        let packet = Packet {version: 1, device: uuid::Uuid::new_v4().to_string(), records: vec![], tombstones: vec![]};
        let mut request = SyncRequest {transport: "webdav".into(), endpoint: "http://127.0.0.1:9/".into(), username: Some("user".into()), password: Some("secret".into()), passphrase: "long password".into(), topic: None};
        let error = webdav(&request, &packet).err().unwrap().to_string();
        assert!(error.contains("HTTPS"), "unexpected error: {error}");
        request.endpoint = "mqtt://127.0.0.1:9".into();
        let error = mqtt(&request, &packet).err().unwrap().to_string();
        assert!(error.contains("TLS"), "unexpected error: {error}");
    }

    #[test]
    fn security_sync_envelopes_have_random_per_message_salts() {
        let packet = Packet {version: 1, device: uuid::Uuid::new_v4().to_string(), records: vec![], tombstones: vec![]};
        let a: serde_json::Value = serde_json::from_str(&encode(&packet, "long password").unwrap()).expect("versioned sync envelope");
        let b: serde_json::Value = serde_json::from_str(&encode(&packet, "long password").unwrap()).unwrap();
        assert_eq!(a["version"], 2);
        assert_ne!(a["salt"], b["salt"]);
    }
    #[test]
    fn actual_lan_offer_accepts_http_client_and_authenticates_snapshot() {
        let a = repository();
        let i = item(&a, "local encrypted transfer");
        let packet = a.sync_packet(uuid::Uuid::new_v4().to_string()).unwrap();
        let offer = lan_offer(packet).unwrap();
        let mut address = reqwest::Url::parse(&offer.address).unwrap();
        address.set_host(Some("127.0.0.1")).unwrap();
        let received = lan_receive(address.as_str()).unwrap();
        assert_eq!(received.records[0].item.id, i.id);
    }
    #[test]
    fn lan_http_never_transmits_the_encryption_secret() {
        let secret = "a".repeat(64);
        let packet = Packet {
            version: 1,
            device: uuid::Uuid::new_v4().to_string(),
            records: vec![],
            tombstones: vec![],
        };
        let payload = encode(&packet, &secret).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!(
            "http://{}/clipboard#{secret}",
            listener.local_addr().unwrap()
        );
        let expected = secret.clone();
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let headers = request_headers(&mut stream).unwrap();
            assert!(!headers.contains(&expected));
            assert!(headers.to_lowercase().contains("authorization: bearer "));
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            stream.write_all(header.as_bytes()).unwrap();
            stream.write_all(payload.as_bytes()).unwrap();
        });
        let received = lan_receive(&address).unwrap();
        assert_eq!(received.device, packet.device);
        worker.join().unwrap();
    }
    fn repository() -> ClipboardRepository {
        ClipboardRepository::open(
            std::env::temp_dir().join(format!("sync-{}.db", uuid::Uuid::new_v4())),
        )
        .unwrap()
    }
    fn item(repo: &ClipboardRepository, text: &str) -> ClipboardItem {
        repo.insert_or_touch(crate::clipboard::types::ClipboardItemDraft {
            item_type: crate::clipboard::types::ClipboardItemType::Text,
            content: Some(text.into()),
            content_path: None,
            content_hash: None,
            preview: text.into(),
            source_app: None,
            size_bytes: text.len() as i64,
        })
        .unwrap()
    }
    #[test]
    fn sync_deduplicates_propagates_deletes_and_rejects_resurrection() {
        let a = repository();
        let b = repository();
        let i = item(&a, "synchronized text");
        let device = uuid::Uuid::new_v4().to_string();
        let packet = a.sync_packet(device.clone()).unwrap();
        assert_eq!(b.merge_packet(packet.clone()).unwrap().imported, 1);
        assert_eq!(b.merge_packet(packet.clone()).unwrap().skipped, 1);
        a.soft_delete(&i.id).unwrap();
        assert_eq!(
            b.merge_packet(a.sync_packet(device).unwrap())
                .unwrap()
                .deleted,
            1
        );
        assert_eq!(b.merge_packet(packet).unwrap().skipped, 1);
        assert!(b.get_item(&i.id).unwrap().is_none());
    }
    #[test]
    fn tag_deletion_syncs_and_stale_snapshots_cannot_restore_associations() {
        let a = repository();
        let b = repository();
        let i = item(&a, "tagged text");
        a.save_tag(Tag {
            id: "work".into(), name: "Work".into(), color: "#123456".into(), sensitive: false,
        }).unwrap();
        a.update_metadata(&[i.id.clone()], Some("keep note"), Some(&["work".into()])).unwrap();
        let device = uuid::Uuid::new_v4().to_string();
        let stale = a.sync_packet(device.clone()).unwrap();
        b.merge_packet(stale.clone()).unwrap();
        let old_version = a.metadata(&i.id).unwrap().modified_at.max(i.updated_at);

        a.delete_tag("work").unwrap();
        assert!(a.metadata(&i.id).unwrap().modified_at > old_version);
        assert_eq!(b.merge_packet(a.sync_packet(device.clone()).unwrap()).unwrap().imported, 1);
        assert!(b.metadata(&i.id).unwrap().tags.is_empty());
        assert_eq!(b.metadata(&i.id).unwrap().note, "keep note");
        assert_eq!(b.merge_packet(stale.clone()).unwrap().skipped, 1);
        assert_eq!(a.merge_packet(stale).unwrap().skipped, 1);
        assert!(a.tags().unwrap().is_empty());
        b.edit_text(&i.id, &i.hash, "edited after deleting tag").unwrap();
        assert_eq!(a.merge_packet(b.sync_packet(device).unwrap()).unwrap().imported, 1);
        assert_eq!(a.get_item(&i.id).unwrap().unwrap().content.as_deref(), Some("edited after deleting tag"));
        assert!(a.metadata(&i.id).unwrap().tags.is_empty());
        assert!(a.tags().unwrap().is_empty());
    }

    #[test]
    fn decrypted_sensitive_records_stay_out_of_sync_without_blocking_public_records() {
        let a = repository();
        let b = repository();
        let private = item(&a, "private content");
        let public = item(&a, "public content");
        let device = uuid::Uuid::new_v4().to_string();
        b.merge_packet(a.sync_packet(device.clone()).unwrap()).unwrap();
        a.save_tag(Tag {
            id: "private".into(), name: "Private".into(), color: "#123456".into(), sensitive: true,
        }).unwrap();
        a.update_metadata_with_key(&[private.id.clone()], Some("private note"), Some(&["private".into()]), Some(&[7; 32])).unwrap();
        a.decrypt_item(&private.id, &[7; 32]).unwrap();
        let meta = a.metadata(&private.id).unwrap();
        assert!(!meta.encrypted && meta.tags.iter().any(|tag| tag.sensitive));
        let packet = a.sync_packet(device).unwrap();
        assert_eq!(packet.records.len(), 1);
        assert_eq!(packet.records[0].item.id, public.id);
        let serialized = serde_json::to_string(&packet).unwrap();
        assert!(!serialized.contains("private content") && !serialized.contains("private note"));
        let report = b.merge_packet(packet).unwrap();
        assert_eq!((report.deleted, report.skipped), (1, 1));
        assert!(b.get_item(&private.id).unwrap().is_none());
        assert!(b.get_item(&public.id).unwrap().is_some());
        assert!(b.tags().unwrap().is_empty());
        // Explicitly removing the sensitive tag opts the decrypted record back into sync.
        a.update_metadata(&[private.id.clone()], None, Some(&[])).unwrap();
        let packet = a.sync_packet(uuid::Uuid::new_v4().to_string()).unwrap();
        assert!(packet.records.iter().any(|r| r.item.id == private.id));
        assert_eq!(b.merge_packet(packet).unwrap().imported, 1);
        assert_eq!(b.get_item(&private.id).unwrap().unwrap().content, private.content);
    }

    #[test]
    fn legacy_sensitive_records_are_skipped_without_rolling_back_public_imports() {
        let a = repository();
        let b = repository();
        let private = item(&a, "legacy private content");
        let public = item(&a, "safe to import");
        let mut packet = a.sync_packet(uuid::Uuid::new_v4().to_string()).unwrap();
        packet.records.iter_mut().find(|r| r.item.id == private.id).unwrap().metadata.tags.push(Tag {
            id: "private".into(), name: "Private".into(), color: "#123456".into(), sensitive: true,
        });
        // Process the private record first to exercise continuation of the batch.
        packet.records.sort_by_key(|r| r.item.id != private.id);
        let report = b.merge_packet(packet).unwrap();
        assert_eq!((report.imported, report.skipped), (1, 1));
        assert!(b.get_item(&private.id).unwrap().is_none());
        assert!(b.get_item(&public.id).unwrap().is_some());
        assert!(b.metadata(&private.id).unwrap().note.is_empty());
        assert!(b.tags().unwrap().is_empty());
    }

    #[test]
    fn local_sensitive_tag_conflicts_skip_only_affected_records() {
        let a = repository();
        let b = repository();
        let conflict = item(&a, "remote tagged content");
        let public = item(&a, "unrelated public record");
        a.save_tag(Tag {
            id: "work".into(), name: "Work".into(), color: "#123456".into(), sensitive: false,
        }).unwrap();
        a.update_metadata(&[conflict.id.clone()], None, Some(&["work".into()])).unwrap();
        b.save_tag(Tag {
            id: "local-private".into(), name: "Work".into(), color: "#654321".into(), sensitive: true,
        }).unwrap();
        let report = b.merge_packet(a.sync_packet(uuid::Uuid::new_v4().to_string()).unwrap()).unwrap();
        assert_eq!((report.imported, report.skipped), (1, 1));
        assert!(b.get_item(&conflict.id).unwrap().is_none());
        assert!(b.get_item(&public.id).unwrap().is_some());
        let tags = b.tags().unwrap();
        assert_eq!(tags.len(), 1);
        assert!(tags[0].sensitive);
        assert_eq!(tags[0].id, "local-private");
    }

    #[test]
    fn remote_updates_and_deletions_preserve_local_decrypted_sensitive_records() {
        let a = repository();
        let b = repository();
        let private = item(&a, "local private content");
        let public = item(&a, "public before edit");
        let device = uuid::Uuid::new_v4().to_string();
        b.merge_packet(a.sync_packet(device.clone()).unwrap()).unwrap();
        a.save_tag(Tag {
            id: "private".into(), name: "Private".into(), color: "#123456".into(), sensitive: true,
        }).unwrap();
        a.update_metadata_with_key(&[private.id.clone()], Some("keep private note"), Some(&["private".into()]), Some(&[7; 32])).unwrap();
        a.decrypt_item(&private.id, &[7; 32]).unwrap();
        b.edit_text(&private.id, &private.hash, "remote overwrite").unwrap();
        b.edit_text(&public.id, &public.hash, "public after edit").unwrap();
        let mut packet = b.sync_packet(device).unwrap();
        let future = chrono::Utc::now().timestamp_micros() + 60_000_000;
        packet.records.iter_mut().find(|r| r.item.id == private.id).unwrap().item.updated_at = future + 1;
        packet.tombstones.push(Tombstone {id: private.id.clone(), modified_at: future});
        let report = a.merge_packet(packet).unwrap();
        assert_eq!((report.imported, report.deleted, report.skipped), (1, 0, 1));
        assert_eq!(a.get_item(&private.id).unwrap().unwrap().content, private.content);
        let meta = a.metadata(&private.id).unwrap();
        assert_eq!(meta.note, "keep private note");
        assert!(meta.tags.iter().any(|tag| tag.sensitive));
        assert_eq!(a.get_item(&public.id).unwrap().unwrap().content.as_deref(), Some("public after edit"));
        assert!(a.sync_packet(uuid::Uuid::new_v4().to_string()).unwrap().records.iter().all(|r| r.item.id != private.id));
    }

    #[test]
    fn failed_metadata_merge_rolls_back_new_record() {
        let a = repository();
        let b = repository();
        let i = item(&a, "must roll back");
        let mut packet = a.sync_packet(uuid::Uuid::new_v4().to_string()).unwrap();
        packet.records[0].metadata.tags.push(Tag {
            id: "invalid".into(),
            name: "invalid".into(),
            color: "wrong".into(),
            sensitive: false,
        });
        assert!(b.merge_packet(packet).is_err());
        assert!(b.get_item(&i.id).unwrap().is_none());
    }
    #[test]
    fn overwrite_restore_survives_sync_and_keeps_real_deletions() {
        use crate::storage::repository::RepositoryImportMode;
        let a = repository();
        let b = repository();
        let mut restored = item(&a, "restore from an old backup");
        restored.created_at = 5;
        restored.updated_at = 10;
        a.conn.execute(
            "UPDATE clipboard_items SET created_at=5,updated_at=10,sort_rank=10 WHERE id=?1",
            [&restored.id],
        ).unwrap();
        let removed = item(&a, "not present in the backup");
        a.update_metadata(&[restored.id.clone()], Some("backup note"), None).unwrap();
        let features = a.feature_backup(&[restored.clone()]).unwrap();
        let device = uuid::Uuid::new_v4().to_string();
        b.merge_packet(a.sync_packet(device.clone()).unwrap()).unwrap();
        b.soft_delete(&restored.id).unwrap();
        let stale_deletion = b.sync_packet(device.clone()).unwrap();

        a.import_items_with_features(&[restored.clone()], RepositoryImportMode::Overwrite, Some(&features)).unwrap();
        let packet = a.sync_packet(device.clone()).unwrap();
        assert!(!packet.tombstones.iter().any(|t| t.id == restored.id));
        assert!(packet.tombstones.iter().any(|t| t.id == removed.id));
        let local = a.get_item(&restored.id).unwrap().unwrap();
        assert_eq!((local.created_at, local.updated_at), (5, 10));
        assert_eq!(a.metadata(&restored.id).unwrap().note, "backup note");
        let report = b.merge_packet(packet).unwrap();
        assert_eq!((report.imported, report.deleted), (1, 1));
        assert!(b.get_item(&restored.id).unwrap().is_some());
        assert!(b.get_item(&removed.id).unwrap().is_none());
        a.merge_packet(stale_deletion).unwrap();
        a.merge_packet(b.sync_packet(device).unwrap()).unwrap();
        assert!(a.get_item(&restored.id).unwrap().is_some());
    }

    #[test]
    fn failed_overwrite_restore_rolls_back_history_metadata_and_tombstones() {
        use crate::storage::repository::RepositoryImportMode;
        let a = repository();
        let original = item(&a, "history before restore");
        a.update_metadata(&[original.id.clone()], Some("original note"), None).unwrap();
        a.conn.execute_batch(
            "CREATE TRIGGER reject_restore_metadata BEFORE INSERT ON item_metadata BEGIN SELECT RAISE(ABORT,'restore metadata failed'); END;",
        ).unwrap();
        let result = a.import_items_transactionally(&[original.clone()], RepositoryImportMode::Overwrite);
        assert!(result.is_err());
        assert_eq!(a.get_item(&original.id).unwrap().unwrap().content, original.content);
        assert_eq!(a.metadata(&original.id).unwrap().note, "original note");
        assert!(a.sync_packet(uuid::Uuid::new_v4().to_string()).unwrap().tombstones.is_empty());
    }
    #[test]
    fn encrypted_snapshot_is_authenticated() {
        let p = Packet {
            version: 1,
            device: uuid::Uuid::new_v4().to_string(),
            records: vec![],
            tombstones: vec![],
        };
        let encoded = encode(&p, "long sync password").unwrap();
        assert!(!encoded.contains(&p.device));
        assert_eq!(
            decode(&encoded, "long sync password").unwrap().device,
            p.device
        );
        assert!(decode(&encoded, "wrong password").is_err());
    }
}

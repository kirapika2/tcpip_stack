//! IP プロトコルの処理
use crate::microps::util::cksum16;
use crate::microps::{net, NetError};
use std::io::Write;

pub const IP_VERSION_IPV4: u8 = 4;

/// IP ヘッダの最小・最大サイズ(バイト単位)
pub const IP_HDR_SIZE_MIN: usize = 20;
pub const IP_HDR_SIZE_MAX: usize = 60;

/// IP パケットにおける最大サイズ(バイト単位)
pub const IP_TOTAL_SIZE_MAX: usize = 65535;
pub const IP_PAYLOAD_SIZE_MAX: usize = IP_TOTAL_SIZE_MAX - IP_HDR_SIZE_MIN;

/// IP アドレスの長さ(バイト単位)
pub const IP_ADDR_LEN: usize = 4;
pub const IP_ADDR_STR_LEN: usize = 15; /* ddd.ddd.ddd.ddd */

pub type IpAddr = [u8; IP_ADDR_LEN]; // IPv4 アドレスを表す型(ネットワークバイトオーダー)

pub const IP_ADDR_ANY: IpAddr = [0x00, 0x00, 0x00, 0x00];
pub const IP_ADDR_BROADCAST: IpAddr = [0xFF, 0xFF, 0xFF, 0xFF];

/// IP ヘッダの構造体(最小サイズ)
#[derive(Debug, Clone, Copy)]
pub struct IpHeader {
    /// バージョン + ヘッダ長
    pub version_ihl: u8,
    /// サービスタイプ(Type of Service)
    pub tos: u8,
    /// パケット全体の長さ(バイト単位)
    pub total_length: u16,
    /// 識別子
    pub id: u16,
    /// フラグメントフラグ + フラグメントオフセット
    pub fragment_offset: u16,
    /// 生存時間(Time to Live)
    pub ttl: u8,
    /// 上位プロトコル
    pub protocol: u8,
    /// ヘッダチェックサム
    pub header_checksum: u16,
    /// 送信元 IP アドレス
    pub src_addr: IpAddr,
    /// 宛先 IP アドレス
    pub dst_addr: IpAddr,
}

impl IpHeader {
    /// IP ヘッダをネットワークバイトオーダー(BE)から読み取る
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < IP_HDR_SIZE_MIN {
            return None;
        }
        Some(Self {
            version_ihl: data[0],
            tos: data[1],
            total_length: u16::from_be_bytes([data[2], data[3]]),
            id: u16::from_be_bytes([data[4], data[5]]),
            fragment_offset: u16::from_be_bytes([data[6], data[7]]),
            ttl: data[8],
            protocol: data[9],
            header_checksum: u16::from_be_bytes([data[10], data[11]]),
            src_addr: data[12..16].try_into().unwrap(),
            dst_addr: data[16..20].try_into().unwrap(),
        })
    }
}

/// フラグメントフラグ (上位 3 ビット)
pub const IP_HDR_FLAG_MF: u16 = 0x2000; // More Fragments フラグ
pub const IP_HDR_FLAG_DF: u16 = 0x4000; // Don't Fragment フラグ
pub const IP_HDR_FLAG_RESERVED: u16 = 0x8000; // 予約済みビット

/// フラグメントオフセット (下位 13 ビット)
pub const IP_HDR_OFFSET_MASK: u16 = 0x1FFF;

/// 文字列を IP アドレスに変換する
pub fn ip_addr_from_str(s: &str) -> Option<IpAddr> {
    let mut addr = [0u8; IP_ADDR_LEN];
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    for (i, part) in parts.iter().enumerate() {
        if let Ok(val) = part.parse::<u8>() {
            addr[i] = val;
        } else {
            return None;
        }
    }
    Some(addr)
}

/// IP アドレスを文字列に変換する
pub fn ip_addr_to_str(addr: &IpAddr) -> String {
    format!("{}.{}.{}.{}", addr[0], addr[1], addr[2], addr[3])
}

/// IP パケットの詳細(ヘッダの内容)を表示する
pub fn ip_print(data: &[u8]) {
    let Some(hdr) = IpHeader::parse(data) else {
        crate::log_error!("ip_print: too short, len={}", data.len());
        return;
    };

    let v = hdr.version_ihl >> 4; // バージョン(上 4bit)
    let hl = hdr.version_ihl & 0x0f; // ヘッダ長(下 4bit)
    let hlen = (hl as u16) << 2; // ヘッダ長(4バイト単位 -> バイト単位)

    // stderr のロックを保持して、出力が他スレッドと混ざらないようにする
    // ブロック全体で stderr をロックするため eprintln! ではなく writeln! を使う
    let mut e = std::io::stderr().lock();
    let _ = writeln!(
        e,
        "        vhl: {:#04x} [v: {}, hl: {} ({})]",
        hdr.version_ihl, v, hl, hlen
    );
    let _ = writeln!(e, "        tos: {:#04x}", hdr.tos);
    let _ = writeln!(
        e,
        "      total: {} (payload: {})",
        hdr.total_length,
        hdr.total_length.saturating_sub(hlen)
    );
    let _ = writeln!(e, "         id: {}", hdr.id);
    let _ = writeln!(
        e,
        "     offset: {:#06x} [flags={:x}, offset={}]",
        hdr.fragment_offset,
        hdr.fragment_offset >> 13,
        hdr.fragment_offset & IP_HDR_OFFSET_MASK
    );
    let _ = writeln!(e, "        ttl: {}", hdr.ttl);
    let _ = writeln!(e, "   protocol: {}", hdr.protocol);
    let _ = writeln!(e, "        sum: {:#06x}", hdr.header_checksum);
    let _ = writeln!(e, "        src: {}", ip_addr_to_str(&hdr.src_addr));
    let _ = writeln!(e, "        dst: {}", ip_addr_to_str(&hdr.dst_addr));
    drop(e); // debugdump! が stderr に出すので、ロックを先に解放しておく
    crate::debugdump!(data);
}

/// IP プロトコルの入力処理
pub fn ip_input(data: &[u8], dev: &net::NetDevice) {
    crate::log_debug!("ip_input: dev={}, len={}", dev.name(), data.len());

    let Some(ip_hdr) = IpHeader::parse(data) else {
        crate::log_error!("ip_input: too short, len={}", data.len());
        return;
    };

    // バージョンチェック
    let v = ip_hdr.version_ihl >> 4; // 上位 4bit
    if v != 4 {
        crate::log_error!("ip_input: IP version error: v={}", v);
        return;
    }
    // ヘッダ長チェック
    let hlen = ((ip_hdr.version_ihl & 0x0f) as usize) << 2; // 下位 4bit が 4 バイト単位の長さ
    if hlen < IP_HDR_SIZE_MIN || data.len() < hlen {
        crate::log_error!(
            "ip_input: IP header length error: len={}, hlen={}",
            data.len(),
            hlen
        );
        return;
    }
    // チェックサム
    if cksum16(&data[..hlen], 0) != 0 {
        crate::log_error!("ip_input: IP header checksum error");
        return;
    }
    // 長さチェック
    let total = ip_hdr.total_length as usize;
    if total < hlen || data.len() < total {
        crate::log_error!(
            "ip_input: IP total length error: len={}, hlen={}, total={}",
            data.len(),
            hlen,
            total
        );
        return;
    }
    // オフセット
    let offset = ip_hdr.fragment_offset;
    if (offset & IP_HDR_FLAG_MF) != 0 || (offset & IP_HDR_OFFSET_MASK) != 0 {
        crate::log_error!("ip_input: IP fragmentation is not supported");
        return;
    }

    // IP パケットの詳細を表示
    ip_print(&data[..total]); // イーサネットのパディングを除いた IP パケット部分を表示
}

/// IP プロトコルの初期化
pub fn ip_init() -> Result<(), NetError> {
    net::net_protocol_register(net::NetProtocolType::IP, ip_input)
        .inspect_err(|e| crate::log_trace!("ip_init: net_protocol_register() failed: {e}"))
}

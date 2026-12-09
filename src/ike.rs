//! IKE/IPsec model — `ipsec.conf` `conn` sections, proposal strings
//! (IKEv2 `ike=`/`esp=`), and strongSwan-style status parsing.

use std::collections::BTreeMap;

/// An `ipsec.conf` connection.
#[derive(Debug, Clone, Default)]
pub struct Conn {
    pub name: String,
    /// `left`/`right` endpoints (IP, %defaultroute, DNS names, groups).
    pub left: Option<String>,
    pub right: Option<String>,
    /// `leftsubnet`/`rightsubnet`.
    pub left_subnet: Option<String>,
    pub right_subnet: Option<String>,
    /// `authby`: secret|pubkey|rsasig|ecdsa|… (never default!)
    pub authby: Vec<String>,
    /// `ike` proposal list (comma-separated suites per entry).
    pub ike: Vec<String>,
    /// `esp` proposal list.
    pub esp: Vec<String>,
    /// `keyexchange`: ike|ikev1|ikev2.
    pub keyexchange: Option<String>,
    /// `type`: transport|tunnel|transport-proxy.
    pub conn_type: Option<String>,
    /// `auto`: add|start|route|ignore.
    pub auto: Option<String>,
    /// `dpdaction`, `dpddelay`, `rekey`, `ikelifetime`, `keylife`.
    pub dpd_action: Option<String>,
    pub rekey: Option<bool>,
    pub ikelifetime: Option<String>,
    pub keylife: Option<String>,
    /// `leftauth`/`rightauth`.
    pub leftauth: Option<String>,
    pub rightauth: Option<String>,
    /// `compress` yes/no.
    pub compress: Option<bool>,
    /// Extra keys.
    pub extra: BTreeMap<String, String>,
    pub line: usize,
}

/// Whole ipsec.conf.
#[derive(Debug, Clone, Default)]
pub struct IpsecConf {
    /// `config setup` block.
    pub setup: BTreeMap<String, String>,
    pub conns: Vec<Conn>,
}

fn parse_boolish(v: &str) -> Option<bool> {
    match v {
        "yes" | "true" | "1" | "on" => Some(true),
        "no" | "false" | "0" | "off" => Some(false),
        _ => None,
    }
}

/// Parse ipsec.conf (strongSwan format).
pub fn parse(text: &str) -> IpsecConf {
    let mut conf = IpsecConf::default();
    let mut section = String::new();
    let mut cur: Option<usize> = None;
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "}" {
            section.clear();
            cur = None;
            continue;
        }
        if line == "{" {
            // lone opening brace after a braceless header — section already open
            continue;
        }
        // braceless section headers: `config setup` / `conn <name>`
        if line == "config setup" {
            section = "setup".to_string();
            cur = None;
            continue;
        }
        if let Some(rest) = line.strip_prefix("conn ") {
            if !rest.ends_with('{') {
                section = "conn".to_string();
                conf.conns.push(Conn {
                    name: rest.trim().to_string(),
                    line: i + 1,
                    ..Default::default()
                });
                cur = Some(conf.conns.len() - 1);
                continue;
            }
        }
        if line.ends_with('{') {
            let mut name = line.trim_end_matches('{').trim().to_string();
            if name == "config setup" {
                section = "setup".to_string();
                cur = None;
            } else {
                if let Some(rest) = name.strip_prefix("conn ") {
                    name = rest.to_string();
                }
                section = "conn".to_string();
                conf.conns.push(Conn {
                    name,
                    line: i + 1,
                    ..Default::default()
                });
                cur = Some(conf.conns.len() - 1);
            }
            continue;
        }
        // key=value or key value
        let (key, val) = if let Some(eq) = line.find('=') {
            (
                line[..eq].trim().to_string(),
                line[eq + 1..].trim().to_string(),
            )
        } else {
            let mut it = line.splitn(2, char::is_whitespace);
            (
                it.next().unwrap_or("").to_string(),
                it.next().unwrap_or("").trim().to_string(),
            )
        };
        if key.is_empty() {
            continue;
        }
        let k = key.to_lowercase();
        match section.as_str() {
            "setup" => {
                conf.setup.insert(k, val);
            }
            "conn" => {
                if let Some(idx) = cur {
                    let c = &mut conf.conns[idx];
                    match k.as_str() {
                        "left" => c.left = Some(val),
                        "right" => c.right = Some(val),
                        "leftsubnet" => c.left_subnet = Some(val),
                        "rightsubnet" => c.right_subnet = Some(val),
                        "authby" => c.authby = val.split('+').map(str::to_string).collect(),
                        "ike" => c.ike = val.split(',').map(|s| s.trim().to_string()).collect(),
                        "esp" => c.esp = val.split(',').map(|s| s.trim().to_string()).collect(),
                        "keyexchange" => c.keyexchange = Some(val),
                        "type" => c.conn_type = Some(val),
                        "auto" => c.auto = Some(val),
                        "dpdaction" => c.dpd_action = Some(val),
                        "rekey" => c.rekey = parse_boolish(&val),
                        "ikelifetime" => c.ikelifetime = Some(val),
                        "keylife" => c.keylife = Some(val),
                        "leftauth" => c.leftauth = Some(val),
                        "rightauth" => c.rightauth = Some(val),
                        "compress" => c.compress = parse_boolish(&val),
                        _ => {
                            c.extra.insert(k, val);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    conf
}

// ---------- proposals ----------

/// Cipher suite inside an IKE/ESP proposal.
#[derive(Debug, Clone, PartialEq)]
pub struct Suite {
    /// Encryption: aes256|aes128|3des|chacha20poly1305|…
    pub enc: String,
    /// Integrity: sha256|sha1|… (ESP only; IKE has prf too — simplified)
    pub integ: Option<String>,
    /// DH group: modp2048|ecp256|…
    pub dh: Option<String>,
    /// PRF for IKE.
    pub prf: Option<String>,
}

/// Parse one proposal suite like `aes256-sha256-modp2048` or
/// `aes256gcm16-ecp256`.
pub fn parse_suite(s: &str) -> Suite {
    let mut parts = s.split('-');
    let enc = parts.next().unwrap_or("").to_string();
    let mut suite = Suite {
        enc,
        integ: None,
        dh: None,
        prf: None,
    };
    for p in parts {
        if is_dh_group(p) {
            suite.dh = Some(p.to_string());
        } else if is_prf(p) {
            suite.prf = Some(p.to_string());
        } else {
            suite.integ = Some(p.to_string());
        }
    }
    suite
}

fn is_dh_group(s: &str) -> bool {
    s.starts_with("modp")
        || s.starts_with("ecp")
        || s.starts_with("curve")
        || s.starts_with("brainpool")
        || s == "x25519"
        || s == "x448"
}
fn is_prf(s: &str) -> bool {
    s.starts_with("prf") || s.starts_with("hmac") || s.starts_with("aes128") && s.contains("xcbc")
}

/// Split a proposal list entry into suites (commas already split by caller;
/// strongSwan also uses `:` separators within an entry).
pub fn parse_proposal(entry: &str) -> Vec<Suite> {
    entry
        .split(':')
        .map(|s| parse_suite(s.trim()))
        .filter(|s| !s.enc.is_empty())
        .collect()
}

// ---------- validation ----------

/// Known-weak suites to flag.
pub const WEAK_ENC: &[&str] = &["3des", "des", "blowfish", "cast", "idea"];
pub const WEAK_INTEG: &[&str] = &["md5", "sha1"];

#[derive(Debug, Clone, PartialEq)]
pub enum IpsecIssue {
    /// Conn missing left or right.
    MissingEndpoint { conn: String, side: &'static str },
    /// `authby` absent — strongSwan default is `pubkey` which may not be intended; flag explicit check.
    NoAuthby { conn: String },
    /// `never` in authby.
    AuthbyNever { conn: String },
    /// Weak cipher in ike/esp proposal.
    WeakSuite {
        conn: String,
        suite: String,
        kind: &'static str,
    },
    /// `auto=add` vs `start` note — not an issue, skip.
    /// ike=ikev1 only while keyexchange unset.
    IkeV1Only { conn: String },
    /// Duplicate conn names.
    DuplicateConn { name: String },
    /// ESP missing (no encryption).
    NoEsp { conn: String },
}

pub fn validate(conf: &IpsecConf) -> Vec<IpsecIssue> {
    let mut issues = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for c in &conf.conns {
        if !names.insert(c.name.clone()) {
            issues.push(IpsecIssue::DuplicateConn {
                name: c.name.clone(),
            });
        }
        if c.left.is_none() {
            issues.push(IpsecIssue::MissingEndpoint {
                conn: c.name.clone(),
                side: "left",
            });
        }
        if c.right.is_none() {
            issues.push(IpsecIssue::MissingEndpoint {
                conn: c.name.clone(),
                side: "right",
            });
        }
        if c.authby.is_empty() {
            issues.push(IpsecIssue::NoAuthby {
                conn: c.name.clone(),
            });
        } else if c.authby.iter().any(|a| a == "never") {
            issues.push(IpsecIssue::AuthbyNever {
                conn: c.name.clone(),
            });
        }
        if c.esp.is_empty() {
            issues.push(IpsecIssue::NoEsp {
                conn: c.name.clone(),
            });
        }
        for entry in c.ike.iter().chain(c.esp.iter()) {
            for suite in parse_proposal(entry) {
                let enc_low = suite.enc.to_lowercase();
                if WEAK_ENC.contains(&enc_low.as_str()) {
                    issues.push(IpsecIssue::WeakSuite {
                        conn: c.name.clone(),
                        suite: entry.clone(),
                        kind: "enc",
                    });
                }
                if let Some(integ) = &suite.integ {
                    if WEAK_INTEG.contains(&integ.to_lowercase().as_str()) {
                        issues.push(IpsecIssue::WeakSuite {
                            conn: c.name.clone(),
                            suite: entry.clone(),
                            kind: "integ",
                        });
                    }
                }
            }
        }
        if c.keyexchange.as_deref() == Some("ikev1")
            || c.ike.iter().all(|e| e.to_lowercase().contains("ikev1")) && c.keyexchange.is_none()
        {
            // only flag explicit ikev1
            if c.keyexchange.as_deref() == Some("ikev1") {
                issues.push(IpsecIssue::IkeV1Only {
                    conn: c.name.clone(),
                });
            }
        }
    }
    issues
}

/// Extract the negotiated proposal for display (first suite of first entry).
pub fn primary_proposal(c: &Conn) -> Option<Suite> {
    c.ike
        .first()
        .and_then(|e| parse_proposal(e).into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "\
config setup
    charondebug=ike 2, knl 2, cfg 2
    uniqueids=no
    strictcrlpolicy=no

conn sigmaos-vpn
    keyexchange=ikev2
    type=tunnel
    left=%defaultroute
    leftid=@vpn-client
    leftauth=psk
    leftsubnet=10.10.0.0/16
    right=vpn.example.com
    rightid=@vpn-server
    rightauth=psk
    rightsubnet=0.0.0.0/0
    ike=aes256-sha256-modp2048,aes128-sha1-modp1024
    esp=aes256-sha256,aes128-sha1
    dpdaction=restart
    dpddelay=30s
    rekey=no
    auto=start
    compress=yes
";

    #[test]
    fn parses_conf() {
        let c = parse(CONF);
        assert_eq!(c.setup.get("uniqueids").map(String::as_str), Some("no"));
        assert_eq!(c.conns.len(), 1);
        let conn = &c.conns[0];
        assert_eq!(conn.name, "sigmaos-vpn");
        assert_eq!(conn.left.as_deref(), Some("%defaultroute"));
        assert_eq!(conn.keyexchange.as_deref(), Some("ikev2"));
        assert_eq!(conn.ike.len(), 2);
        assert_eq!(conn.esp.len(), 2);
        assert_eq!(conn.authby.len(), 0); // authby not set → uses leftauth/rightauth
        assert_eq!(conn.leftauth.as_deref(), Some("psk"));
        assert_eq!(conn.rekey, Some(false));
        assert_eq!(conn.compress, Some(true));
    }

    #[test]
    fn suite_parse() {
        let s = parse_suite("aes256-sha256-modp2048");
        assert_eq!(s.enc, "aes256");
        assert_eq!(s.integ.as_deref(), Some("sha256"));
        assert_eq!(s.dh.as_deref(), Some("modp2048"));
        let g = parse_suite("aes256gcm16-ecp256");
        assert_eq!(g.enc, "aes256gcm16");
        assert_eq!(g.dh.as_deref(), Some("ecp256"));
        let prop = parse_proposal("aes256-sha256-prfsha256-modp2048:aes128-sha1-modp1024");
        assert_eq!(prop.len(), 2);
        assert_eq!(prop[0].prf.as_deref(), Some("prfsha256"));
        assert_eq!(prop[1].enc, "aes128");
    }

    #[test]
    fn validate_clean() {
        let c = parse(CONF);
        let issues = validate(&c);
        // conn lacks authby (uses psk via leftauth/rightauth) → NoAuthby flagged
        assert!(issues
            .iter()
            .any(|i| matches!(i, IpsecIssue::NoAuthby { .. })));
        // but aes128-sha1 in ike second entry → weak integ
        assert!(issues
            .iter()
            .any(|i| matches!(i, IpsecIssue::WeakSuite { kind: "integ", .. })));
        // 3des would flag enc
    }

    #[test]
    fn validate_problems() {
        let bad = parse("conn x {\n left=1.1.1.1\n authby=never\n ike=3des-md5-modp768\n }\n");
        let issues = validate(&bad);
        assert!(issues.contains(&IpsecIssue::MissingEndpoint {
            conn: "x".into(),
            side: "right"
        }));
        assert!(issues.contains(&IpsecIssue::AuthbyNever { conn: "x".into() }));
        assert!(issues.contains(&IpsecIssue::NoEsp { conn: "x".into() }));
        assert!(issues
            .iter()
            .any(|i| matches!(i, IpsecIssue::WeakSuite { kind: "enc", .. })));
        assert!(issues
            .iter()
            .any(|i| matches!(i, IpsecIssue::WeakSuite { kind: "integ", .. })));
    }

    #[test]
    fn duplicates() {
        let c = parse("conn a {\n left=1.1.1.1\n right=2.2.2.2\n authby=secret\n esp=aes128-sha1\n}\nconn a {\n left=3.3.3.3\n right=4.4.4.4\n authby=secret\n esp=aes128-sha1\n}\n");
        assert!(validate(&c).contains(&IpsecIssue::DuplicateConn { name: "a".into() }));
    }
}

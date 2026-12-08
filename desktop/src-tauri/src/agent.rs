//! The Agent's identity and Pairings: its TLS certificate, the paired Decks with their
//! tokens, one-time pairing codes and proof checks. See docs/protocol.md.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Link {
    Usb,
    Wifi,
}

impl Link {
    fn as_str(self) -> &'static str {
        match self {
            Link::Usb => "usb",
            Link::Wifi => "wifi",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct PairedDeck {
    id: String,
    name: String,
    token: String,
}

/// What the window may know about a paired Deck: never its token.
#[derive(Clone, PartialEq, Serialize)]
pub struct DeckInfo {
    pub id: String,
    pub name: String,
}

struct Code {
    value: String,
    link: Link,
    expires: Instant,
}

/// USB codes are redeemed by the Deck within seconds; QR codes need time to walk over and scan.
fn code_lifetime(link: Link) -> Duration {
    match link {
        Link::Usb => Duration::from_secs(30),
        Link::Wifi => Duration::from_secs(120),
    }
}

pub struct Agent {
    dir: PathBuf,
    /// Short public ID, taken from the certificate so it can't drift from it.
    pub id: String,
    /// SHA-256 of the certificate; Decks pin it (it travels in the pairing QR).
    pub fingerprint: String,
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    decks: Mutex<Vec<PairedDeck>>,
    codes: Mutex<Vec<Code>>,
}

impl Agent {
    pub fn load(dir: PathBuf) -> Agent {
        let _ = fs::create_dir_all(&dir);
        // Kept across restarts: a new certificate would break every Wi-Fi Deck's pin.
        let (cert_der, key_der) = match (
            fs::read(dir.join("cert.der")),
            fs::read(dir.join("key.der")),
        ) {
            (Ok(c), Ok(k)) => (c, k),
            _ => {
                let made = rcgen::generate_simple_self_signed(vec!["pocketdeck".to_string()])
                    .expect("could not create the TLS certificate");
                let (c, k) = (made.cert.der().to_vec(), made.signing_key.serialize_der());
                let saved = write_private(&dir.join("cert.der"), &c)
                    .and_then(|_| write_private(&dir.join("key.der"), &k));
                if let Err(e) = saved {
                    eprintln!("could not save the TLS certificate: {e}");
                }
                (c, k)
            }
        };
        let fingerprint = hex::encode(Sha256::digest(&cert_der));
        let decks = fs::read(dir.join("decks.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Agent {
            id: fingerprint[..16].to_string(),
            fingerprint,
            cert_der,
            key_der,
            decks: Mutex::new(decks),
            codes: Mutex::new(Vec::new()),
            dir,
        }
    }

    /// A one-time code, redeemable only on `link` and only briefly (see `code_lifetime`).
    pub fn issue_code(&self, link: Link) -> String {
        let value = random_hex(16);
        let mut codes = self.codes.lock().unwrap();
        codes.retain(|c| c.expires > Instant::now());
        codes.push(Code {
            value: value.clone(),
            link,
            expires: Instant::now() + code_lifetime(link),
        });
        value
    }

    /// Redeems a code for a fresh per-Deck token. A code is gone after its first use.
    pub fn pair(&self, code: &str, link: Link, deck_id: &str, name: &str) -> Option<String> {
        let redeemed = {
            let mut codes = self.codes.lock().unwrap();
            let i = codes
                .iter()
                .position(|c| same(c.value.as_bytes(), code.as_bytes()))?;
            let c = codes.remove(i);
            c.link == link && c.expires > Instant::now()
        };
        if !redeemed || !valid_id(deck_id) {
            return None;
        }
        let token = random_hex(32);
        let mut decks = self.decks.lock().unwrap();
        decks.retain(|d| d.id != deck_id);
        let name = name
            .chars()
            .filter(|c| !c.is_control())
            .take(60)
            .collect::<String>();
        decks.push(PairedDeck {
            id: deck_id.to_string(),
            name,
            token: token.clone(),
        });
        self.save(&decks);
        Some(token)
    }

    /// Checks a Deck's answer to `nonce`. The Link is part of what is signed, so an answer
    /// given on one Link can't be replayed on the other.
    pub fn verify(&self, deck_id: &str, link: Link, nonce: &str, proof_hex: &str) -> bool {
        let decks = self.decks.lock().unwrap();
        let Some(deck) = decks.iter().find(|d| d.id == deck_id) else {
            return false;
        };
        let Ok(proof) = hex::decode(proof_hex) else {
            return false;
        };
        let mut mac = Hmac::<Sha256>::new_from_slice(deck.token.as_bytes())
            .expect("HMAC takes any key length");
        mac.update(proof_message(link, nonce).as_bytes());
        mac.verify_slice(&proof).is_ok()
    }

    pub fn is_paired(&self, deck_id: &str) -> bool {
        self.decks.lock().unwrap().iter().any(|d| d.id == deck_id)
    }

    pub fn forget(&self, deck_id: &str) {
        let mut decks = self.decks.lock().unwrap();
        decks.retain(|d| d.id != deck_id);
        self.save(&decks);
    }

    pub fn paired(&self) -> Vec<DeckInfo> {
        let decks = self.decks.lock().unwrap();
        decks
            .iter()
            .map(|d| DeckInfo {
                id: d.id.clone(),
                name: d.name.clone(),
            })
            .collect()
    }

    pub fn wifi_enabled(&self) -> bool {
        fs::read_to_string(self.dir.join("wifi")).is_ok_and(|s| s.trim() == "on")
    }

    pub fn set_wifi_enabled(&self, on: bool) {
        let _ = fs::write(self.dir.join("wifi"), if on { "on" } else { "off" });
    }

    fn save(&self, decks: &[PairedDeck]) {
        let json = serde_json::to_vec_pretty(decks).expect("decks serialize");
        if let Err(e) = write_private(&self.dir.join("decks.json"), &json) {
            eprintln!("could not save paired Decks: {e}");
        }
    }
}

/// What a Deck signs with its token. The Deck builds the same string (AgentLink.kt).
fn proof_message(link: Link, nonce: &str) -> String {
    format!("pocketdeck/1|{}|{}", link.as_str(), nonce)
}

pub fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).expect("OS random source unavailable");
    hex::encode(b)
}

/// Constant-time comparison so a code can't be guessed byte by byte from response timing.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Owner-only on Unix: these files hold secrets.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(path)?.write_all(bytes)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn temp_agent() -> Agent {
        Agent::load(std::env::temp_dir().join(format!("pocketdeck-test-{}", random_hex(8))))
    }

    pub fn sign(token: &str, link: Link, nonce: &str) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(token.as_bytes()).unwrap();
        mac.update(proof_message(link, nonce).as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    #[test]
    fn codes_are_single_use_and_tied_to_their_link() {
        let agent = temp_agent();
        let usb = agent.issue_code(Link::Usb);
        assert!(
            agent.pair(&usb, Link::Wifi, "deck-1", "Phone").is_none(),
            "USB code used over Wi-Fi"
        );
        assert!(
            agent.pair(&usb, Link::Usb, "deck-1", "Phone").is_none(),
            "code reused after a failed try"
        );

        let usb = agent.issue_code(Link::Usb);
        assert!(agent.pair(&usb, Link::Usb, "deck-1", "Phone").is_some());
        assert!(
            agent.pair(&usb, Link::Usb, "deck-1", "Phone").is_none(),
            "code reused"
        );
        assert!(
            agent
                .pair("made-up", Link::Usb, "deck-1", "Phone")
                .is_none()
        );

        let wifi = agent.issue_code(Link::Wifi);
        assert!(
            agent.pair(&wifi, Link::Wifi, "bad id!", "Phone").is_none(),
            "unsafe Deck ID"
        );
    }

    #[test]
    fn expired_codes_are_refused() {
        let agent = temp_agent();
        let code = agent.issue_code(Link::Usb);
        agent.codes.lock().unwrap()[0].expires = Instant::now() - Duration::from_secs(1);
        assert!(agent.pair(&code, Link::Usb, "deck-1", "Phone").is_none());
        assert!(
            code_lifetime(Link::Usb) <= Duration::from_secs(30),
            "USB codes must stay short-lived"
        );
    }

    #[test]
    fn proofs_check_token_link_and_pairing() {
        let agent = temp_agent();
        let token = agent
            .pair(&agent.issue_code(Link::Usb), Link::Usb, "deck-1", "Phone")
            .unwrap();

        assert!(agent.verify("deck-1", Link::Wifi, "n1", &sign(&token, Link::Wifi, "n1")));
        assert!(
            !agent.verify("deck-1", Link::Usb, "n1", &sign(&token, Link::Wifi, "n1")),
            "cross-Link replay"
        );
        assert!(
            !agent.verify("deck-1", Link::Wifi, "n2", &sign(&token, Link::Wifi, "n1")),
            "old nonce"
        );
        assert!(!agent.verify("deck-1", Link::Wifi, "n1", &sign("wrong", Link::Wifi, "n1")));
        assert!(!agent.verify("deck-2", Link::Wifi, "n1", &sign(&token, Link::Wifi, "n1")));

        agent.forget("deck-1");
        assert!(
            !agent.verify("deck-1", Link::Wifi, "n1", &sign(&token, Link::Wifi, "n1")),
            "forgotten Deck"
        );
    }

    #[test]
    fn identity_and_pairings_survive_a_restart() {
        let agent = temp_agent();
        agent
            .pair(&agent.issue_code(Link::Usb), Link::Usb, "deck-1", "Phone")
            .unwrap();
        let again = Agent::load(agent.dir.clone());
        assert_eq!(again.fingerprint, agent.fingerprint);
        assert!(again.is_paired("deck-1"));
    }
}

//! The Wi-Fi Link: a TLS listener on the network plus an mDNS announcement, both only
//! while Wi-Fi is switched on in the Agent.

use std::sync::{Arc, Mutex};

use mdns_sd::{ServiceDaemon, ServiceInfo};
use tauri::{AppHandle, Manager, async_runtime::JoinHandle};
use tokio::net::TcpListener;
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        self,
        pki_types::{CertificateDer, PrivateKeyDer},
    },
};

use crate::{agent::Agent, deck::WIFI_PORT};

pub struct Running {
    task: JoinHandle<()>,
    mdns: ServiceDaemon,
}

/// Switches Wi-Fi on or off and remembers the choice for the next start.
pub async fn set(app: &AppHandle, on: bool) -> Result<(), String> {
    let agent = app.state::<Arc<Agent>>().inner().clone();
    agent.set_wifi_enabled(on);
    let previous = app.state::<Mutex<Option<Running>>>().lock().unwrap().take();
    if let Some(r) = previous {
        r.task.abort(); // closes the listener; open Wi-Fi connections notice wifi_on and close
        let _ = r.mdns.shutdown();
    }
    if !on {
        crate::update(app, |s| {
            s.wifi_on = false;
            s.wifi_error = None;
        });
        return Ok(());
    }
    match start(app, &agent).await {
        Ok(running) => {
            *app.state::<Mutex<Option<Running>>>().lock().unwrap() = Some(running);
            crate::update(app, |s| {
                s.wifi_on = true;
                s.wifi_error = None;
            });
            Ok(())
        }
        Err(e) => {
            crate::update(app, |s| {
                s.wifi_on = false;
                s.wifi_error = Some(e.clone());
            });
            Err(e)
        }
    }
}

async fn start(app: &AppHandle, agent: &Agent) -> Result<Running, String> {
    // The provider is picked explicitly so rustls never has to guess (and panic) at runtime.
    // shortcut: ring has no post-quantum key exchange (hence the deprecation); switch to aws-lc-rs
    // once its C build is painless on Windows. Old Android TLS stacks can't use PQ anyway.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(agent.cert_der.clone())],
            PrivateKeyDer::Pkcs8(agent.key_der.clone().into()),
        )
        .map_err(|e| format!("TLS setup failed: {e}"))?;
    let listener = TcpListener::bind(("0.0.0.0", WIFI_PORT))
        .await
        .map_err(|e| format!("Can't listen on port {WIFI_PORT}: {e}"))?;

    let mdns = ServiceDaemon::new().map_err(|e| format!("mDNS failed: {e}"))?;
    let service = ServiceInfo::new(
        "_pocketdeck._tcp.local.",
        &format!("PocketDeck-{}", agent.id),
        &format!("pocketdeck-{}.local.", agent.id),
        "",
        WIFI_PORT,
        &[("id", agent.id.as_str())][..],
    )
    .map_err(|e| format!("mDNS failed: {e}"))?
    .enable_addr_auto();
    // A Deck still finds the Agent by its last known address if mDNS is blocked.
    if let Err(e) = mdns.register(service) {
        eprintln!("mDNS announcement failed: {e}");
    }

    let task = tauri::async_runtime::spawn(crate::deck::serve_wifi(
        app.clone(),
        listener,
        TlsAcceptor::from(Arc::new(tls)),
    ));
    Ok(Running { task, mdns })
}

//! The host's stable identity and trusted clock, shared by every plugin call of one BIMCraft installation.
//!
//! Both live in the user's BIMCraft configuration folder, beside `favorites.json` and `update.json`, never in a plugin's
//! data folder: clearing or reinstalling a plugin, or pointing `BIMCRAFT_PLUGINS` elsewhere, leaves them as they are.
//! They are resolved when a plugin first asks (`bimcraft.info` or a recorded failure), so loading a plugins folder that
//! never calls them touches no file.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::Log;
use crate::clock::TrustedClock;
use crate::host_identity::HostIdentity;

/// What `bimcraft.info` reports of the host: its id, whether the id is bound across restarts, and the trusted clock.
pub struct HostFacts {
    pub id: String,
    pub binding: bool,
    pub clock: Arc<TrustedClock>,
}

/// The host context of a plugins folder: resolved lazily once and shared across calls, plugins and folder reloads.
pub struct Host {
    config: Option<PathBuf>,
    log: Arc<Log>,
    session: bool,
    facts: OnceLock<Arc<HostFacts>>,
}

impl Host {
    /// A host whose `host.json` and `clock.json` live in `config` (the user's BIMCraft configuration folder).
    pub fn new(config: Option<PathBuf>, log: Arc<Log>) -> Arc<Host> {
        Arc::new(Host { config, log, session: false, facts: OnceLock::new() })
    }

    /// A host with no disk: a random session id, no binding and an untrusted in-memory clock. For calls without a
    /// plugins folder (`Runtime::invoke` in tests and embedders) and for tests that don't ask about the installation.
    pub fn session(log: Arc<Log>) -> Arc<Host> {
        Arc::new(Host { config: None, log, session: true, facts: OnceLock::new() })
    }

    /// The resolved identity and clock, loaded on first use.
    pub fn facts(&self) -> &HostFacts {
        self.facts.get_or_init(|| {
            if self.session {
                let identity = HostIdentity::session();
                let clock = Arc::new(TrustedClock::session(Arc::clone(&self.log)));
                Arc::new(HostFacts { id: identity.id, binding: identity.binding, clock })
            } else {
                let identity = HostIdentity::load(self.config.as_deref(), &self.log);
                let clock = Arc::new(TrustedClock::load(self.config.as_deref(), Arc::clone(&self.log)));
                Arc::new(HostFacts { id: identity.id, binding: identity.binding, clock })
            }
        })
    }
}

/// The user's BIMCraft configuration folder, where `favorites.json` and `update.json` live, never the plugins folder.
pub fn default_config() -> Option<PathBuf> {
    bimcraft_core::favorites::default_path().and_then(|favorites| favorites.parent().map(Path::to_path_buf))
}

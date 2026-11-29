//! The Telegram session, which is what proves an account is signed in.
//!
//! grammers ships sessions that live in memory or in a file of their own.
//! Neither fits here: the session is the account, so it has to go through the
//! vault like every other secret. This one keeps the state in memory and can
//! hand it back as a snapshot, which the session trait on its own cannot do.

use std::sync::{Mutex, MutexGuard};

use grammers_session::types::{
    ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState,
};
use grammers_session::{BoxFuture, Session, SessionData};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Bumped when the snapshot layout changes, so an old one is refused instead
/// of being read as something it is not.
const SNAPSHOT_VERSION: u16 = 1;

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("the session lock was poisoned by a panic")]
    Poisoned,
    #[error("snapshot format {0} is not one this build understands")]
    UnknownVersion(u16),
    #[error("the snapshot is damaged: {0}")]
    Malformed(#[from] serde_json::Error),
}

/// A session kept in memory, with a way to get the state back out.
pub struct VaultSession(Mutex<SessionData>);

impl VaultSession {
    /// A session that has never signed in. Starts with the datacenters
    /// grammers knows about, so the first connection has somewhere to go.
    pub fn new() -> Self {
        Self(Mutex::new(SessionData::default()))
    }

    /// Rebuilds a session from what [`VaultSession::snapshot`] produced.
    pub fn restore(snapshot: &[u8]) -> Result<Self, SessionError> {
        // The version is read on its own first. Checking it after a full parse
        // would mean a future layout fails as damaged rather than as too new.
        let tagged: Tagged = serde_json::from_slice(snapshot)?;
        if tagged.version != SNAPSHOT_VERSION {
            return Err(SessionError::UnknownVersion(tagged.version));
        }

        let snapshot: Snapshot = serde_json::from_slice(snapshot)?;
        Ok(Self(Mutex::new(SessionData {
            home_dc: snapshot.home_dc,
            dc_options: snapshot
                .dc_options
                .into_iter()
                .map(|option| (option.id, option))
                .collect(),
            peer_infos: snapshot.peers.into_iter().map(|p| (p.id(), p)).collect(),
            updates_state: snapshot.updates,
        })))
    }

    /// The whole session as bytes, ready for the vault to seal.
    pub fn snapshot(&self) -> Result<Zeroizing<Vec<u8>>, SessionError> {
        let data = self.data()?;
        let snapshot = Snapshot {
            version: SNAPSHOT_VERSION,
            home_dc: data.home_dc,
            dc_options: data.dc_options.values().cloned().collect(),
            peers: data.peer_infos.values().cloned().collect(),
            updates: data.updates_state.clone(),
        };
        Ok(Zeroizing::new(serde_json::to_vec(&snapshot)?))
    }

    fn data(&self) -> Result<MutexGuard<'_, SessionData>, SessionError> {
        self.0.lock().map_err(|_| SessionError::Poisoned)
    }
}

impl Default for VaultSession {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for VaultSession {
    /// Never the contents. A session in a log is a signed in account in a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VaultSession { .. }")
    }
}

/// Just enough of a snapshot to find out whether we can read the rest.
#[derive(Deserialize)]
struct Tagged {
    version: u16,
}

/// Datacenters and peers are stored as lists rather than maps. Their keys are
/// already inside each value, and JSON cannot key a map by an integer newtype.
#[derive(Serialize, Deserialize)]
struct Snapshot {
    version: u16,
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peers: Vec<PeerInfo>,
    updates: UpdatesState,
}

impl Session for VaultSession {
    type Error = SessionError;

    fn home_dc_id(&self) -> Result<i32, SessionError> {
        Ok(self.data()?.home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(async move {
            self.data()?.home_dc = dc_id;
            Ok(())
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, SessionError> {
        Ok(self.data()?.dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), SessionError>> {
        let dc_option = dc_option.clone();
        Box::pin(async move {
            self.data()?.dc_options.insert(dc_option.id, dc_option);
            Ok(())
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, SessionError>> {
        Box::pin(async move { Ok(self.data()?.peer_infos.get(&peer).cloned()) })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(async move {
            self.data()?
                .peer_infos
                .entry(peer.id())
                .or_insert_with(|| peer.clone())
                .extend_info(&peer);
            Ok(())
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, SessionError>> {
        Box::pin(async move { Ok(self.data()?.updates_state.clone()) })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), SessionError>> {
        Box::pin(async move {
            let mut data = self.data()?;
            match update {
                UpdateState::All(state) => data.updates_state = state,
                UpdateState::Primary { pts, date, seq } => {
                    data.updates_state.pts = pts;
                    data.updates_state.date = date;
                    data.updates_state.seq = seq;
                }
                UpdateState::Secondary { qts } => data.updates_state.qts = qts,
                UpdateState::Channel { id, pts } => {
                    data.updates_state.channels.retain(|c| c.id != id);
                    data.updates_state.channels.push(ChannelState { id, pts });
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{KdfParams, Vault};

    fn test_params() -> KdfParams {
        KdfParams {
            memory_kib: 8,
            iterations: 1,
            parallelism: 1,
        }
    }

    #[test]
    fn a_new_session_knows_where_to_connect() {
        let session = VaultSession::new();
        let home = session.home_dc_id().unwrap();
        assert!(session.dc_option(home).unwrap().is_some());
    }

    fn a_user() -> PeerInfo {
        PeerInfo::User {
            id: 777,
            auth: None,
            bot: Some(false),
            is_self: Some(true),
        }
    }

    #[tokio::test]
    async fn a_snapshot_restores_what_the_session_held() {
        let session = VaultSession::new();
        session.set_home_dc_id(4).await.unwrap();
        session.cache_peer(a_user()).await.unwrap();
        session
            .set_update_state(UpdateState::Primary {
                pts: 42,
                date: 1700,
                seq: 7,
            })
            .await
            .unwrap();
        session
            .set_update_state(UpdateState::Channel { id: 12, pts: 9 })
            .await
            .unwrap();

        let restored = VaultSession::restore(&session.snapshot().unwrap()).unwrap();

        assert_eq!(restored.home_dc_id().unwrap(), 4);
        assert_eq!(restored.peer(a_user().id()).await.unwrap(), Some(a_user()));
        let state = restored.updates_state().await.unwrap();
        assert_eq!((state.pts, state.date, state.seq), (42, 1700, 7));
        assert_eq!(state.channels.len(), 1);
        assert_eq!((state.channels[0].id, state.channels[0].pts), (12, 9));
    }

    #[test]
    fn a_snapshot_from_a_newer_build_is_refused() {
        let session = VaultSession::new();
        let snapshot = session.snapshot().unwrap();
        let bumped = String::from_utf8(snapshot.to_vec())
            .unwrap()
            .replace(r#""version":1"#, r#""version":2"#);

        assert!(matches!(
            VaultSession::restore(bumped.as_bytes()),
            Err(SessionError::UnknownVersion(2))
        ));
    }

    #[test]
    fn garbage_is_refused() {
        assert!(matches!(
            VaultSession::restore(b"not a session"),
            Err(SessionError::Malformed(_))
        ));
    }

    #[test]
    fn a_snapshot_goes_through_the_vault_and_comes_back() {
        let (vault, _) = Vault::create_with("correct horse", test_params()).unwrap();
        let session = VaultSession::new();

        let sealed = vault
            .seal(b"session", &session.snapshot().unwrap())
            .unwrap();
        let opened = vault.open(b"session", &sealed).unwrap();

        let restored = VaultSession::restore(&opened).unwrap();
        assert_eq!(
            restored.home_dc_id().unwrap(),
            session.home_dc_id().unwrap()
        );
    }

    #[test]
    fn the_session_is_not_printed() {
        assert_eq!(format!("{:?}", VaultSession::new()), "VaultSession { .. }");
    }
}

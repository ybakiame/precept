//! Connection authority: which credential a peer presented. No persisted
//! registry, operator rights or token diagnostics.
use crate::{Access, Credential, Error, Result, Stream};
use serde_json::json;
use subtle::ConstantTimeEq;

/// The daemon's peer admission: the per-launch credentials.
#[derive(Clone, Default)]
pub struct Peers;
/// No secret is copied into the connection handle.
#[derive(Clone)]
pub struct Peer {
    access: Access,
}
impl Peer {
    pub fn access(&self) -> Access {
        self.access.clone()
    }
}
impl Peers {
    pub async fn accept(&self, stream: &mut Stream, credentials: &[Credential]) -> Result<Peer> {
        let hello: crate::Hello = serde_json::from_value(crate::read_frame(stream).await?)
            .map_err(|_| Error::Unauthorized)?;
        if hello.api_version != crate::API_VERSION {
            return Err(Error::Version);
        }
        let c = credentials
            .iter()
            .find(|c| bool::from(c.token.ct_eq(&hello.credential)))
            .ok_or(Error::Unauthorized)?;
        let peer = Peer {
            access: c.access.clone(),
        };
        crate::write_frame(
            stream,
            &json!({"api_version":crate::API_VERSION,"ready":true,"access":peer.access}),
        )
        .await?;
        Ok(peer)
    }
}

//! Experimental content protection. Table keys and graph topology stay visible.
use super::*;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use std::sync::Arc;
const CHECK: TableDefinition<u8, &[u8]> = TableDefinition::new("key-check");

#[derive(Clone)]
pub(super) struct Codec {
    pub(super) id: GraphId,
    cipher: Option<Arc<XChaCha20Poly1305>>,
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Header,
    Node,
    Edge,
    Index,
}

impl Codec {
    pub(super) fn new(id: GraphId, key: Option<&[u8; 32]>) -> Self {
        Self {
            id,
            cipher: key.map(|k| Arc::new(XChaCha20Poly1305::new(k.into()))),
        }
    }
    fn context(&self, kind: Kind, id: u128, rev: u64) -> Vec<u8> {
        let mut data = b"tantu-v2".to_vec();
        data.extend(self.id.0.to_be_bytes());
        data.push(kind as u8);
        data.extend(id.to_be_bytes());
        data.extend(rev.to_be_bytes());
        data
    }
    pub(super) fn encode(&self, kind: Kind, id: u128, rev: u64, data: Vec<u8>) -> Result<Vec<u8>> {
        let Some(cipher) = &self.cipher else {
            return Ok(data);
        };
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce).map_err(storage)?;
        let bytes = cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &data,
                    aad: &self.context(kind, id, rev),
                },
            )
            .map_err(|_| storage("encryption failed"))?;
        Ok([nonce.as_slice(), &bytes].concat())
    }
    pub(super) fn decode(&self, kind: Kind, id: u128, rev: u64, data: &[u8]) -> Result<Vec<u8>> {
        let Some(cipher) = &self.cipher else {
            return Ok(data.to_vec());
        };
        let (nonce, msg) = data
            .split_at_checked(24)
            .ok_or_else(|| storage("invalid protected record"))?;
        cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg,
                    aad: &self.context(kind, id, rev),
                },
            )
            .map_err(|_| storage("record authentication failed"))
    }
    pub(super) fn write_header(&self, tx: &redb::WriteTransaction) -> Result<()> {
        let mut check = tx.open_table(CHECK)?;
        if self.cipher.is_some() {
            check.insert(0, self.encode(Kind::Header, 0, 0, vec![])?.as_slice())?;
        }
        Ok(())
    }
    pub(super) fn unlock(read: &ReadTransaction, key: Option<&[u8; 32]>) -> Result<Self> {
        let meta = read.open_table(META)?;
        if meta.get("version")?.map(|v| v.value()) != Some(VERSION) {
            return Err(storage("unsupported graph format"));
        }
        let id = GraphId(
            meta.get("graph")?
                .ok_or_else(|| storage("missing graph id"))?
                .value(),
        );
        let codec = Self::new(id, key);
        let check = read.open_table(CHECK)?;
        match (check.get(0)?, key) {
            (Some(data), Some(_)) => {
                codec.decode(Kind::Header, 0, 0, data.value())?;
            }
            (None, None) => {}
            _ => return Err(storage("wrong protection mode")),
        }
        Ok(codec)
    }
}

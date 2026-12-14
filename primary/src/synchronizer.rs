// Copyright(C) Facebook, Inc. and its affiliates.
use crate::error::DagResult;
use crate::header_waiter::WaiterMessage;
use crate::messages::{worker_batch_key, Header};
use crypto::{Digest, PublicKey};
use std::collections::HashMap;
use store::Store;
use tokio::sync::mpsc::Sender;

/// Checks local worker receipts and delegates missing batches to the HeaderWaiter.
#[derive(Clone)]
pub struct Synchronizer {
    pub(crate) edges: crate::edge_metadata::EdgeMetadata,
    name: PublicKey,
    store: Store,
    tx_header_waiter: Sender<WaiterMessage>,
}

impl Synchronizer {
    pub fn new(name: PublicKey, store: Store, tx_header_waiter: Sender<WaiterMessage>) -> Self {
        Self {
            edges: Default::default(),
            name,
            store,
            tx_header_waiter,
        }
    }

    /// Returns `true` if we are missing any transactions of the payload. If we don't have them,
    /// synchronize with other nodes (through our workers), and re-schedule processing of the
    /// header for when we will have its complete payload.
    pub async fn missing_payload(&mut self, header: &Header) -> DagResult<bool> {
        // We don't store the payload of our own workers.
        if header.author == self.name {
            return Ok(false);
        }

        let mut missing = HashMap::new();
        for (digest, worker_id) in header.payload.iter() {
            let key = worker_batch_key(digest, *worker_id);
            if self.store.read(key).await?.is_none() {
                missing.insert(digest.clone(), *worker_id);
            }
        }

        if missing.is_empty() {
            return Ok(false);
        }

        let wait = if self.edges.recovery_requested(&header.block_digest()) {
            WaiterMessage::SyncRecoveryBatches(missing, header.clone())
        } else {
            WaiterMessage::SyncBatches(missing, header.clone())
        };
        self.tx_header_waiter
            .send(wait)
            .await
            .expect("Failed to send sync batch request");
        Ok(true)
    }

    pub async fn committed(&mut self, blocks: Vec<(Digest, Digest)>) {
        if !blocks.is_empty() {
            self.tx_header_waiter
                .send(WaiterMessage::Committed(blocks))
                .await
                .expect("Failed to clear committed dependency requests");
        }
    }
}

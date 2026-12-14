// Copyright(C) Facebook, Inc. and its affiliates.
use crate::messages::worker_batch_key;
use config::WorkerId;
use crypto::Digest;
use store::Store;
use tokio::sync::mpsc::Receiver;

/// Receives batches' digests of other authorities. These are only needed to verify incoming
/// headers (ie. make sure we have their payload).
pub struct PayloadReceiver {
    /// The persistent storage.
    store: Store,
    /// Receives batches' digests from the network.
    rx_workers: Receiver<(Digest, WorkerId)>,
}

impl PayloadReceiver {
    pub fn spawn(store: Store, rx_workers: Receiver<(Digest, WorkerId)>) {
        tokio::spawn(async move {
            Self { store, rx_workers }.run().await;
        });
    }

    async fn run(&mut self) {
        while let Some((digest, worker_id)) = self.rx_workers.recv().await {
            let key = worker_batch_key(&digest, worker_id);
            self.store.write(key, Vec::default()).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::StoreCommand;
    use tokio::sync::mpsc::channel;
    use tokio::time::{timeout, Duration};

    #[tokio::test]
    async fn payload_receiver_writes_each_receipt_to_store() {
        let (tx_store, mut rx_store) = channel(8);
        let store = Store::from_channel(tx_store);
        let (tx_workers, rx_workers) = channel(8);

        PayloadReceiver::spawn(store, rx_workers);

        let d1 = Digest([11; 32]);
        let d2 = Digest([12; 32]);
        tx_workers.send((d1.clone(), 0)).await.unwrap();
        tx_workers.send((d2.clone(), 0)).await.unwrap();

        let mut written = Vec::new();
        timeout(Duration::from_secs(2), async {
            while written.len() < 2 {
                match rx_store.recv().await.unwrap() {
                    StoreCommand::Write(key, _) => written.push(key),
                    other => panic!(
                        "Unexpected store command: {:?}",
                        std::mem::discriminant(&other)
                    ),
                }
            }
        })
        .await
        .expect("PayloadReceiver did not enqueue receipt writes");
        assert_eq!(
            written,
            vec![worker_batch_key(&d1, 0), worker_batch_key(&d2, 0)]
        );
    }
}

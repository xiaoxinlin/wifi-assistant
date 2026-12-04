//! Device labels and history.

use std::sync::Arc;

use crate::api::model::{DeviceMeta, KnownDevice};
use crate::api::STORE;
use crate::store::Store;

/// Clones the store handle without holding the global mutex afterwards.
async fn open() -> Result<Arc<Store>, String> {
    let guard = STORE.lock().await;
    guard
        .as_ref()
        .map(Arc::clone)
        .ok_or_else(|| "核心尚未初始化".to_owned())
}

/// Every device any sweep has ever found, with the user's labels.
pub async fn store_known_devices() -> Vec<KnownDevice> {
    match open().await {
        Ok(store) => store.data().devices.values().cloned().collect(),
        Err(_) => Vec::new(),
    }
}

/// Sets or replaces the labels of a device. Labelling a device that has not
/// been seen yet creates a bare entry, so users can prepare for it.
pub async fn store_set_device_meta(id: String, meta: DeviceMeta) -> Result<(), String> {
    let store = open().await?;
    store.update(|data| {
        if !data.set_meta(&id, meta.clone()) {
            data.devices.insert(
                id.clone(),
                KnownDevice {
                    id: id.clone(),
                    meta,
                    ..KnownDevice::default()
                },
            );
        }
    })
}

/// Removes a remembered device together with its labels.
pub async fn store_forget_device(id: String) -> Result<(), String> {
    let store = open().await?;
    store.update(|data| {
        data.forget(&id);
    })
}

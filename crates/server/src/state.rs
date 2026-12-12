//! Shared app state. Later tasks add their parts (db, adapter, scheduler) through [`Extensions`].

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use prr_core::secrets::SecretStore;
use tokio::sync::Notify;

use crate::ai::AiCtx;
use crate::assets::AssetSource;
use crate::factory::Adapters;
use crate::review::ReviewCache;
use crate::sync::SyncCtx;

/// Type-keyed bag of shared values. Insert at startup, fetch with [`Extensions::get`].
#[derive(Default)]
pub struct Extensions(RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>);

impl Extensions {
    pub fn insert<T: Send + Sync + 'static>(&self, value: T) {
        if let Ok(mut m) = self.0.write() {
            m.insert(TypeId::of::<T>(), Arc::new(value));
        }
    }

    /// The value of type `T`, made with `make` the first time it is asked for.
    pub fn get_or_insert_with<T: Send + Sync + 'static>(&self, make: impl FnOnce() -> T) -> Arc<T> {
        let fresh: Arc<T> = Arc::new(make());
        let mut m = self.0.write().unwrap_or_else(PoisonError::into_inner);
        let any = m
            .entry(TypeId::of::<T>())
            .or_insert_with(|| fresh.clone() as Arc<dyn Any + Send + Sync>)
            .clone();
        any.downcast::<T>().unwrap_or(fresh)
    }

    pub fn get<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        let m = self.0.read().ok()?;
        let any = m.get(&TypeId::of::<T>())?.clone();
        any.downcast::<T>().ok()
    }
}

/// State handed to every handler. Cheap to clone.
#[derive(Clone)]
pub struct AppState {
    /// The bound port (known after bind, used by the Host and Origin checks).
    pub port: u16,
    /// Session token. Never log it.
    pub token: Arc<str>,
    pub assets: Arc<dyn AssetSource>,
    pub db: prr_core::db::Db,
    /// Config dir and the files in it.
    pub paths: Arc<prr_core::paths::Paths>,
    /// Notified to start a graceful shutdown.
    pub shutdown: Arc<Notify>,
    /// Turns `true` once shutdown has started. Long-lived streams end on it.
    pub stopping: tokio::sync::watch::Receiver<bool>,
    /// Extension point for later tasks.
    pub ext: Arc<Extensions>,
    /// Where forge tokens live. Tokens never leave it except into an adapter.
    pub secrets: Arc<dyn SecretStore>,
    /// Shown in the UI when the file fallback was chosen without being asked for.
    pub secret_warning: Option<Arc<str>>,
    /// Adapter per forge, built from the stored secret of its account.
    pub adapters: Arc<Adapters>,
    /// Scheduler handle, event channel, latest budget and banner.
    pub sync: Arc<SyncCtx>,
    /// Review screen caches: file lists, last known heads, the adapter.
    pub review: Arc<ReviewCache>,
    /// AI job service: queue, engines, run pipeline (M5).
    pub ai: Arc<AiCtx>,
    /// The clone `prr start` ran in (M8 spec 4.7). Offered, never set by itself.
    pub detected_checkout: Option<Arc<crate::checkout::DetectedCheckout>>,
    /// Update notice: the program's updater and the "Later" choices (decisions 196 to 198).
    pub update: Arc<crate::update::UpdateCtx>,
}

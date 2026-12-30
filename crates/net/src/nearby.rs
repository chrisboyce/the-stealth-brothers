//! Finds friends on the same Wi-Fi by asking the local network (mDNS), so that
//! playing in one house does not depend on the internet.
//!
//! This announces the device's ID and local address on that network only.
//! Knowing them does not get anyone past the door.

use bevy::prelude::*;
use iroh::EndpointId;
use iroh::address_lookup::{AddressLookup, EndpointData, Error, Item};
use iroh_mdns_address_lookup::MdnsAddressLookup;
use n0_future::boxed::BoxStream;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::sync::Notify;

/// Without a network the search cannot start. Try again this often.
const RETRY: Duration = Duration::from_secs(5);

#[derive(Component, Clone, Debug, Default)]
pub struct Nearby(Arc<Inner>);

#[derive(Debug, Default)]
struct Inner {
    search: Mutex<Option<MdnsAddressLookup>>,
    published: Mutex<Option<EndpointData>>,
    restart: Notify,
}

impl Nearby {
    /// Look again from scratch: after sleep the network may be another one.
    pub fn restart(&self) {
        self.0.restart.notify_one();
    }

    /// Keeps the search going until the endpoint is gone.
    pub fn run(&self, id: EndpointId) -> impl Future<Output = ()> + Send + use<> {
        run(Arc::downgrade(&self.0), id)
    }
}

async fn run(inner: Weak<Inner>, id: EndpointId) {
    while let Some(inner) = inner.upgrade() {
        if inner.search.lock().unwrap().is_none()
            && let Ok(search) = MdnsAddressLookup::builder().build(id)
        {
            if let Some(data) = &*inner.published.lock().unwrap() {
                search.publish(data);
            }
            *inner.search.lock().unwrap() = Some(search);
        }
        tokio::select! {
            () = inner.restart.notified() => *inner.search.lock().unwrap() = None,
            () = tokio::time::sleep(RETRY) => {}
        }
    }
}

impl AddressLookup for Nearby {
    fn publish(&self, data: &EndpointData) {
        *self.0.published.lock().unwrap() = Some(data.clone());
        if let Some(search) = &*self.0.search.lock().unwrap() {
            search.publish(data);
        }
    }

    fn resolve(&self, id: EndpointId) -> Option<BoxStream<Result<Item, Error>>> {
        self.0.search.lock().unwrap().as_ref()?.resolve(id)
    }
}

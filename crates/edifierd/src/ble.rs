//! Finding the speaker and opening its GATT control channel with BlueZ.

use std::pin::Pin;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use bluer::gatt::WriteOp;
use bluer::gatt::remote::{Characteristic, CharacteristicWriteRequest};
use bluer::{Adapter, Address, Device, DiscoveryFilter, DiscoveryTransport, Uuid};
use edifier_core::proto::{AdvertisedInfo, gatt};
use futures_util::Stream;

/// How often the scan results are checked while searching.
const SCAN_POLL: Duration = Duration::from_millis(700);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

fn uuid(s: &str) -> Uuid {
    s.parse().expect("GATT UUID constants are valid")
}

/// A speaker seen advertising.
#[derive(Debug)]
pub struct Found {
    pub device: Device,
    pub xor_key: Option<u8>,
}

/// Scans until a speaker advertising the Edifier control service is in range.
pub async fn find(adapter: &Adapter) -> Result<Found> {
    let filter = DiscoveryFilter {
        uuids: [uuid(gatt::M90_ADVERTISED_SERVICE)].into(),
        transport: DiscoveryTransport::Le,
        ..DiscoveryFilter::default()
    };
    adapter.set_discovery_filter(filter).await.context("setting the discovery filter")?;
    // Discovery runs while this stream is alive. Devices BlueZ already knows are only candidates
    // if they were heard during this scan (RSSI present): a cached entry may be asleep.
    let _discovery = adapter.discover_devices().await.context("starting discovery")?;
    loop {
        for address in adapter.device_addresses().await? {
            if let Some(found) = candidate(adapter, address).await? {
                return Ok(found);
            }
        }
        tokio::time::sleep(SCAN_POLL).await;
    }
}

async fn candidate(adapter: &Adapter, address: Address) -> Result<Option<Found>> {
    let device = adapter.device(address)?;
    if device.rssi().await?.is_none() {
        return Ok(None);
    }
    let advertised = uuid(gatt::M90_ADVERTISED_SERVICE);
    let has_service = device.uuids().await?.is_some_and(|u| u.contains(&advertised));
    let info = device
        .manufacturer_data()
        .await?
        .and_then(|m| m.get(&gatt::EDIFIER_COMPANY_ID).and_then(|d| AdvertisedInfo::parse(d)));
    if !has_service && info.is_none() {
        return Ok(None);
    }
    Ok(Some(Found { device, xor_key: info.and_then(|i| i.xor_key) }))
}

/// GATT control channel of a connected speaker.
pub struct Channel {
    write: Characteristic,
    pub notifications: Pin<Box<dyn Stream<Item = Vec<u8>> + Send>>,
}

impl std::fmt::Debug for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Channel").finish_non_exhaustive()
    }
}

impl Channel {
    pub async fn write(&self, bytes: &[u8]) -> Result<()> {
        let req = CharacteristicWriteRequest { op_type: WriteOp::Command, ..CharacteristicWriteRequest::default() };
        self.write.write_ext(bytes, &req).await.context("GATT write")
    }
}

/// Connects and subscribes to notifications.
pub async fn open(device: &Device) -> Result<Channel> {
    if !device.is_connected().await? {
        tokio::time::timeout(CONNECT_TIMEOUT, device.connect()).await.context("connection timed out")??;
    }
    // `services()` waits for BlueZ to finish service discovery, which takes about 2 s on the M90.
    let service_uuid = uuid(gatt::M90_SERVICE);
    let mut service = None;
    for s in device.services().await.context("GATT service discovery")? {
        if s.uuid().await? == service_uuid {
            service = Some(s);
        }
    }
    let Some(service) = service else { bail!("the device has no Edifier control service") };

    let (notify_uuid, write_uuid) = (uuid(gatt::NOTIFY_CHARACTERISTIC), uuid(gatt::WRITE_CHARACTERISTIC));
    let (mut notify, mut write) = (None, None);
    for c in service.characteristics().await? {
        let id = c.uuid().await?;
        if id == notify_uuid {
            notify = Some(c);
        } else if id == write_uuid {
            write = Some(c);
        }
    }
    let (Some(notify), Some(write)) = (notify, write) else { bail!("control characteristics missing") };
    let notifications = Box::pin(notify.notify().await.context("enabling notifications")?);
    Ok(Channel { write, notifications })
}

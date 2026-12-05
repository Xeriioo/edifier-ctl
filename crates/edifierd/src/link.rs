//! The link manager: find the speaker, connect, read its state, execute jobs, and start over
//! whenever the link drops (standby, out of range, adapter off).

use std::collections::VecDeque;
use std::future::Future;
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use bluer::{Adapter, DeviceEvent, DeviceProperty};
use edifier_core::i18n::tr;
use edifier_core::proto::model::PairedStatus;
use edifier_core::proto::{AppCode, Command, Frame, FrameDecoder, Header, Reply};
use edifier_core::{Change, Link, Snapshot, text, trf};
use futures_util::StreamExt as _;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Instant, sleep, timeout_at};
use tracing::{debug, info, warn};

use crate::ble::{self, Channel};

/// A query the speaker has not answered by then is treated as unanswered.
const QUERY_TIMEOUT: Duration = Duration::from_millis(1500);
/// Setters are confirmed by their read-back, so their own reply is only waited for briefly.
const SETTER_TIMEOUT: Duration = Duration::from_millis(600);
/// Safety-net poll. The speaker pushes its changes, this only detects a dead link.
const POLL_EVERY: Duration = Duration::from_secs(30);
const RETRY_AFTER: Duration = Duration::from_secs(3);
/// Connecting a paired phone took about 2.5 s on hardware; its final status comes after `Pending`.
const PAIRED_TIMEOUT: Duration = Duration::from_secs(10);

/// Work submitted by a client. `change: None` re-reads the whole state.
#[derive(Debug)]
pub struct Job {
    pub change: Option<Change>,
    pub done: oneshot::Sender<Result<(), String>>,
}

type State = watch::Sender<Snapshot>;

fn set_link(state: &State, link: Link, address: Option<String>) {
    state.send_if_modified(|s| {
        let changed = s.link != link || s.address != address;
        s.link = link;
        s.address = address;
        changed
    });
}

/// Runs `fut` while answering every incoming job with `reason`.
async fn rejecting<T>(fut: impl Future<Output = T>, jobs: &mut mpsc::Receiver<Job>, reason: &str) -> T {
    tokio::pin!(fut);
    loop {
        tokio::select! {
            out = &mut fut => return out,
            Some(job) = jobs.recv() => { let _ = job.done.send(Err(reason.to_owned())); }
        }
    }
}

pub async fn run(state: State, mut jobs: mpsc::Receiver<Job>) {
    loop {
        if let Err(e) = cycle(&state, &mut jobs).await {
            warn!("{e:#}");
        }
        let reason = match state.borrow().link {
            Link::NoAdapter => tr("pas d'adaptateur Bluetooth", "no Bluetooth adapter"),
            Link::AdapterOff => tr("le Bluetooth du PC est désactivé", "Bluetooth is off on this PC"),
            _ => tr("enceinte non connectée", "speaker not connected"),
        };
        rejecting(sleep(RETRY_AFTER), &mut jobs, reason).await;
    }
}

async fn adapter() -> Result<Adapter> {
    let session = bluer::Session::new().await.context("connecting to BlueZ")?;
    session.default_adapter().await.context("no Bluetooth adapter")
}

/// One search → connect → serve cycle. Returns when the link is gone.
async fn cycle(state: &State, jobs: &mut mpsc::Receiver<Job>) -> Result<()> {
    let adapter = match adapter().await {
        Ok(a) => a,
        Err(e) => {
            set_link(state, Link::NoAdapter, None);
            return Err(e);
        }
    };
    if !adapter.is_powered().await? {
        // Fails when rfkill blocks the adapter; the user has to unblock it.
        if adapter.set_powered(true).await.is_err() || !adapter.is_powered().await? {
            set_link(state, Link::AdapterOff, None);
            bail!("adapter {} is off", adapter.name());
        }
    }

    set_link(state, Link::Searching, None);
    info!("searching for the speaker");
    let found = rejecting(
        ble::find(&adapter),
        jobs,
        tr("enceinte introuvable (en veille ?)", "speaker not found (in standby?)"),
    )
    .await?;
    let address = found.device.address().to_string();
    set_link(state, Link::Connecting, Some(address.clone()));
    info!(%address, xor = found.xor_key.is_some(), "speaker found, connecting");

    let channel = match rejecting(ble::open(&found.device), jobs, tr("connexion en cours", "connecting")).await {
        Ok(c) => c,
        Err(e) => {
            let _ = found.device.disconnect().await;
            return Err(e.context(format!("connecting to {address}")));
        }
    };
    let mut events = found.device.events().await?;
    let mut session = Session { channel, decoder: FrameDecoder::new(found.xor_key), xor: found.xor_key, state };
    let result = async {
        rejecting(session.sync(), jobs, tr("lecture de l'état en cours", "reading the speaker's state")).await?;
        set_link(state, Link::Connected, Some(address.clone()));
        info!(%address, "connected");
        session.serve(jobs, &mut events).await
    }
    .await;
    set_link(state, Link::Searching, None);
    let _ = found.device.disconnect().await;
    result.context("link lost")
}

struct Session<'a> {
    channel: Channel,
    decoder: FrameDecoder,
    xor: Option<u8>,
    state: &'a State,
}

impl Session<'_> {
    /// Next complete frame from the notifications. `None` when the notification stream ended.
    /// Cancel-safe: partial frames stay in the decoder.
    async fn next_frame(&mut self) -> Option<Frame> {
        loop {
            while let Some(result) = self.decoder.next_frame() {
                match result {
                    Ok(frame) => return Some(frame),
                    Err(e) => warn!("dropped bytes from the speaker: {e}"),
                }
            }
            let bytes = self.channel.notifications.next().await?;
            debug!(rx = %hex(&bytes));
            self.decoder.push(&bytes);
        }
    }

    /// Folds a frame from the speaker into the published state.
    fn absorb(&self, frame: &Frame) {
        if frame.header == Header::Request {
            return;
        }
        match Reply::parse(frame) {
            Ok(Reply::Ack { opcode, ok: false, .. }) => warn!("speaker answered {opcode:#04x} with a negative ack"),
            Ok(reply) => {
                self.state.send_if_modified(|s| s.speaker.apply(&reply));
            }
            Err(e) => warn!("unreadable reply {:?}: {e}", frame),
        }
    }

    /// Sends one command and waits up to `wait` for the frame that answers it, absorbing
    /// everything else that arrives meanwhile. `Ok(None)` when nothing answered in time.
    async fn transact(&mut self, command: &Command, wait: Duration) -> Result<Option<Frame>> {
        let frame = command.to_frame()?;
        let key = frame.key();
        let bytes = frame.encode(self.xor)?;
        debug!(tx = %hex(&bytes), ?command);
        self.channel.write(&bytes).await?;
        if !command.expects_reply() {
            return Ok(None);
        }
        self.wait_for(key, Instant::now() + wait, command).await
    }

    /// Waits for the next frame with `key`, absorbing everything else meanwhile.
    async fn wait_for(&mut self, key: (AppCode, u8), deadline: Instant, command: &Command) -> Result<Option<Frame>> {
        loop {
            match timeout_at(deadline, self.next_frame()).await {
                Err(_) => {
                    debug!(?command, "no reply");
                    return Ok(None);
                }
                Ok(None) => bail!("notification stream closed"),
                Ok(Some(reply)) => {
                    self.absorb(&reply);
                    if reply.key() == key {
                        return Ok(Some(reply));
                    }
                }
            }
        }
    }

    /// Sends a connect or disconnect request and waits for its final status.
    async fn paired_request(&mut self, command: &Command) -> Result<(), String> {
        let deadline = Instant::now() + PAIRED_TIMEOUT;
        let mut reply = self.transact(command, PAIRED_TIMEOUT).await.map_err(|e| format!("{e:#}"))?;
        loop {
            let status = match reply.as_ref().map(Reply::parse) {
                Some(Ok(Reply::PairedDeviceResult { status, .. })) => status,
                Some(Ok(other)) => return Err(trf!("réponse inattendue : {other:?}", "unexpected reply: {other:?}")),
                Some(Err(e)) => return Err(e.to_string()),
                None => return Err(tr("l'enceinte n'a pas répondu", "the speaker did not answer").into()),
            };
            if status != PairedStatus::Pending {
                return text::paired_failure(status).map_or(Ok(()), Err);
            }
            let key = command.to_frame().map_err(|e| e.to_string())?.key();
            reply = self.wait_for(key, deadline, command).await.map_err(|e| format!("{e:#}"))?;
        }
    }

    /// Reads every setting.
    async fn sync(&mut self) -> Result<()> {
        let mut missing = Vec::new();
        for command in &Command::SYNC {
            if self.transact(command, QUERY_TIMEOUT).await?.is_none() {
                missing.push(command);
            }
        }
        if !missing.is_empty() {
            warn!(?missing, "queries left unanswered");
        }
        Ok(())
    }

    /// Plans a change, sends it, then reads back what it touched so the state reflects what the
    /// speaker actually did.
    async fn execute(&mut self, change: &Change) -> Result<(), String> {
        let now = self.state.borrow().speaker.clone();
        let commands = change.plan(&now).map_err(|e| e.to_string())?;
        let mut read_backs: Vec<Command> = Vec::new();
        for command in &commands {
            if matches!(command, Command::ConnectPaired(_) | Command::DisconnectPaired(_)) {
                self.paired_request(command).await?;
            } else {
                self.transact(command, SETTER_TIMEOUT).await.map_err(|e| format!("{e:#}"))?;
            }
            if let Some(rb) = command.read_back()
                && !read_backs.contains(&rb)
            {
                read_backs.push(rb);
            }
        }
        for rb in &read_backs {
            if self.transact(rb, QUERY_TIMEOUT).await.map_err(|e| format!("{e:#}"))?.is_none() {
                return Err(
                    tr("l'enceinte n'a pas confirmé le changement", "the speaker did not confirm the change").into()
                );
            }
        }
        Ok(())
    }

    async fn serve(
        &mut self,
        jobs: &mut mpsc::Receiver<Job>,
        events: &mut (impl futures_util::Stream<Item = DeviceEvent> + Unpin),
    ) -> Result<()> {
        let mut backlog: VecDeque<Job> = VecDeque::new();
        let mut poll = tokio::time::interval_at(Instant::now() + POLL_EVERY, POLL_EVERY);
        let mut silent_polls = 0;
        loop {
            if let Some(job) = next_job(&mut backlog) {
                let result = match &job.change {
                    Some(change) => self.execute(change).await,
                    None => self.sync().await.map_err(|e| format!("{e:#}")),
                };
                if let Err(e) = &result {
                    warn!(change = ?job.change, "{e}");
                }
                let _ = job.done.send(result);
                continue;
            }
            tokio::select! {
                job = jobs.recv() => {
                    let Some(job) = job else { return Ok(()) };
                    backlog.push_back(job);
                    while let Ok(more) = jobs.try_recv() {
                        backlog.push_back(more);
                    }
                }
                frame = self.next_frame() => match frame {
                    Some(frame) => self.absorb(&frame),
                    None => return Err(anyhow!("notification stream closed")),
                },
                event = events.next() => match event {
                    Some(DeviceEvent::PropertyChanged(DeviceProperty::Connected(false))) | None => {
                        return Err(anyhow!("speaker disconnected"));
                    }
                    Some(_) => {}
                },
                _ = poll.tick() => {
                    if self.transact(&Command::QueryVolume, QUERY_TIMEOUT).await?.is_some() {
                        silent_polls = 0;
                    } else {
                        silent_polls += 1;
                        if silent_polls >= 3 {
                            bail!("speaker stopped answering");
                        }
                    }
                }
            }
        }
    }
}

/// Pops the next job. Consecutive absolute volume changes (a dragged slider) collapse into the
/// last one; the skipped ones succeed, since their value is superseded.
fn next_job(backlog: &mut VecDeque<Job>) -> Option<Job> {
    let mut job = backlog.pop_front()?;
    while matches!(job.change, Some(Change::Volume(_)))
        && matches!(backlog.front().map(|j| &j.change), Some(Some(Change::Volume(_))))
    {
        let _ = job.done.send(Ok(()));
        job = backlog.pop_front()?;
    }
    Some(job)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use edifier_core::proto::model::Volume;

    use super::*;

    fn job(change: Change) -> (Job, oneshot::Receiver<Result<(), String>>) {
        let (done, rx) = oneshot::channel();
        (Job { change: Some(change), done }, rx)
    }

    #[test]
    fn dragged_volume_collapses_to_last_value() {
        let vol = |n| Change::Volume(Volume::new(n).unwrap());
        let (j10, mut r10) = job(vol(10));
        let (j11, mut r11) = job(vol(11));
        let (j12, _r12) = job(vol(12));
        let (save, _r_save) = job(Change::PowerSave(true));
        let mut backlog = VecDeque::from([j10, j11, j12, save]);
        let first = next_job(&mut backlog).unwrap();
        assert_eq!(first.change, Some(vol(12)));
        assert_eq!(r10.try_recv().unwrap(), Ok(()));
        assert_eq!(r11.try_recv().unwrap(), Ok(()));
        assert_eq!(next_job(&mut backlog).unwrap().change, Some(Change::PowerSave(true)));
        assert!(next_job(&mut backlog).is_none());
    }
}

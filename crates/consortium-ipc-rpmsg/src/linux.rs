// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0
//! Tokio adapter for Linux rpmsg_char. Connect under a caller-owned deadline.
use crate::{
    Params,
    session::{Packet, control},
    wire::MTU,
};
use consortium_core::{Connect, RecvTransport, SendTransport, Split, TransportError, ipc::hello};
use std::{
    format,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{FileTypeExt, OpenOptionsExt},
    path::{Path, PathBuf},
    string::String,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{Interest, unix::AsyncFd},
    time::sleep,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("RPMsg peer restarted, reconnect the channel")]
    PeerRestarted,
    #[error("another process owns {0}")]
    Busy(PathBuf),
    #[error("permission denied opening {0}")]
    PermissionDenied(PathBuf),
    #[error("multiple matching RPMsg devices, specify a unique destination address")]
    Ambiguous,
    #[error("schema mismatch: expected {expected:#x}, got {actual:#x}")]
    SchemaMismatch { expected: u64, actual: u64 },
    #[error("invalid RPMsg frame")]
    InvalidFrame,
    #[error("payload exceeds the negotiated MTU")]
    FrameTooLarge,
    #[error("receive buffer too small, retry with a larger buffer")]
    BufferTooSmall,
    #[error("RPMsg channel is not connected")]
    NotConnected,
    #[error("RPMsg halves belong to different channels")]
    DifferentChannels,
    #[error(transparent)]
    Io(io::Error),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        match e.raw_os_error() {
            Some(libc::EPIPE | libc::ENETRESET | libc::ENODEV | libc::ECONNRESET) => {
                Self::PeerRestarted
            }
            _ => Self::Io(e),
        }
    }
}

struct Selector {
    remoteproc: String,
    service: String,
    address: Option<u32>,
}

impl Selector {
    fn matches(&self, path: &Path) -> io::Result<bool> {
        // The class entry is a symlink into the owning remoteproc's device tree.
        let real = path.canonicalize()?;
        if !real
            .ancestors()
            .any(|p| p.file_name().is_some_and(|n| n == self.remoteproc.as_str()))
        {
            return Ok(false);
        }
        if fs::read_to_string(real.join("name"))?.trim_end() != self.service {
            return Ok(false);
        }
        // rpmsg_char emits the u32 destination with a signed %d format.
        let dst = fs::read_to_string(real.join("dst"))?;
        let dst = dst
            .trim()
            .parse::<i32>()
            .map(|v| v as u32)
            .or_else(|_| dst.trim().parse::<u32>())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        Ok(self.address.is_none_or(|addr| addr == dst))
    }

    fn discover(&self, class: &Path, dev: &Path) -> Result<Option<PathBuf>, Error> {
        let entries = match fs::read_dir(class) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        let mut found = None;
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            if !name
                .to_str()
                .and_then(|s| s.strip_prefix("rpmsg"))
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            {
                continue;
            }
            match self.matches(&entry.path()) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Ok(false) => continue,
                Err(e) => return Err(e.into()),
                _ => {}
            }
            if found.replace(dev.join(name)).is_some() {
                return Err(Error::Ambiguous);
            }
        }
        Ok(found)
    }

    async fn open(
        &self,
        class: &Path,
        dev: &Path,
        mut open: impl FnMut(&Path) -> io::Result<File>,
    ) -> Result<Port, Error> {
        loop {
            if let Some(node) = self.discover(class, dev)? {
                match open(&node) {
                    Ok(file) => {
                        // A restart can reuse a minor between lookup and open.
                        if self.discover(class, dev)?.as_ref() == Some(&node) {
                            return Port::new(file);
                        }
                    }
                    Err(e) if e.raw_os_error() == Some(libc::EBUSY) => {
                        return Err(Error::Busy(node));
                    }
                    Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                        return Err(Error::PermissionDenied(node));
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
            }
            sleep(Duration::from_millis(50)).await;
        }
    }
}

struct Port(AsyncFd<File>);

impl Port {
    fn new(file: File) -> Result<Self, Error> {
        // SAFETY: File owns its descriptor and we never replace it or expose
        // mutable access while the registration exists.
        let fd = unsafe { AsyncFd::register_with_interest(file, Interest::READABLE) }
            .map_err(io::Error::from)?;
        Ok(Self(fd))
    }

    async fn read(&self, buf: &mut [u8; MTU]) -> Result<usize, Error> {
        loop {
            let mut ready = self.0.readable().await?;
            match ready.try_io(|fd| fd.get_ref().read(buf)) {
                Err(_) => continue,
                Ok(Err(e)) if e.kind() == io::ErrorKind::Interrupted => continue,
                // Readiness can still describe the preceding packet at EOF.
                // A character device, unlike a closed socket, may deliver
                // a legitimate zero-length foreign message.
                Ok(Ok(0))
                    if ready.ready().is_read_closed()
                        || self.0.get_ref().metadata()?.file_type().is_socket() =>
                {
                    return Err(Error::PeerRestarted);
                }
                Ok(result) => return Ok(result?),
            }
        }
    }

    async fn write(&self, data: &[u8]) -> Result<(), Error> {
        // Vendor virtio drivers can omit POLLOUT. Never wait on writable().
        let mut delay = 1;
        loop {
            match self.0.get_ref().write(data) {
                Ok(n) if n == data.len() => return Ok(()),
                Ok(_) => return Err(Error::InvalidFrame),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    sleep(Duration::from_millis(delay)).await;
                    delay = (delay * 2).min(16);
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}

/// Linux host. The index identifies remoteprocN, independent of the rpmsg minor.
pub struct Linux {
    selector: Selector,
    nonce: u32,
    port: Option<Arc<Port>>,
    params: Option<Params>,
}

impl Linux {
    /// Omit the address only for a unique service on this remote processor.
    pub fn new(index: u32, service: impl Into<String>, address: Option<u32>) -> Self {
        Self {
            selector: Selector {
                remoteproc: format!("remoteproc{index}"),
                service: service.into(),
                address,
            },
            nonce: 0,
            port: None,
            params: None,
        }
    }

    async fn handshake(&mut self, port: Port, params: Params) -> Result<(), Error> {
        if let Params::Consortium(expected) = params {
            self.nonce = hello::next_nonce(self.nonce);
            let request = hello::Frame {
                kind: hello::Kind::Hello,
                fingerprint: expected,
                nonce: self.nonce,
            };
            port.write(&control(hello::encode(request))).await?;
            let mut buf = [0; MTU];
            loop {
                let n = port.read(&mut buf).await?;
                if let Some(Packet::Control(reply)) = params.decode(&buf[..n])
                    && reply.kind == hello::Kind::Ack
                    && reply.nonce == self.nonce
                {
                    if reply.fingerprint != expected {
                        return Err(Error::SchemaMismatch {
                            expected,
                            actual: reply.fingerprint,
                        });
                    }
                    break;
                }
            }
        }
        self.port = Some(Arc::new(port));
        self.params = Some(params);
        Ok(())
    }

    /// Close the old descriptor before discovering a replacement.
    pub fn reunite(mut tx: Tx, rx: Rx) -> Result<Self, Error> {
        match (&tx.0.port, &rx.port) {
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => {}
            _ => return Err(Error::DifferentChannels),
        }
        tx.0.port = None;
        tx.0.params = None;
        Ok(tx.0)
    }
}

impl TransportError for Linux {
    type Error = Error;
}
impl Connect for Linux {
    type Params = Params;
    async fn connect(&mut self, params: Params) -> Result<(), Error> {
        self.port = None;
        self.params = None;
        let port = self
            .selector
            .open(Path::new("/sys/class/rpmsg"), Path::new("/dev"), |node| {
                OpenOptions::new()
                    .read(true)
                    .write(true)
                    .custom_flags(libc::O_NONBLOCK)
                    .open(node)
            })
            .await?;
        self.handshake(port, params).await
    }
}

pub struct Tx(Linux);
pub struct Rx {
    port: Option<Arc<Port>>,
    params: Option<Params>,
    bytes: [u8; MTU],
    pending: Option<usize>,
}

impl Split for Linux {
    type Tx = Tx;
    type Rx = Rx;
    fn split(self) -> (Tx, Rx) {
        let rx = Rx {
            port: self.port.clone(),
            params: self.params,
            bytes: [0; MTU],
            pending: None,
        };
        (Tx(self), rx)
    }
}
impl TransportError for Tx {
    type Error = Error;
}
impl TransportError for Rx {
    type Error = Error;
}

impl SendTransport for Tx {
    async fn send(&mut self, data: &[u8]) -> Result<(), Error> {
        let mut buf = [0; MTU];
        let frame = self
            .0
            .params
            .ok_or(Error::NotConnected)?
            .data(data, &mut buf)
            .ok_or(Error::FrameTooLarge)?;
        self.0
            .port
            .as_ref()
            .ok_or(Error::NotConnected)?
            .write(frame)
            .await
    }
    fn max_send_size(&self) -> usize {
        self.0.params.map_or(0, Params::mtu)
    }
}

impl RecvTransport for Rx {
    async fn recv(&mut self, out: &mut [u8]) -> Result<usize, Error> {
        let params = self.params.ok_or(Error::NotConnected)?;
        let port = self.port.as_ref().ok_or(Error::NotConnected)?;
        loop {
            let len = match self.pending.take() {
                Some(n) => n,
                None => port.read(&mut self.bytes).await?,
            };
            if let Packet::Data(data) = params
                .decode(&self.bytes[..len])
                .ok_or(Error::InvalidFrame)?
            {
                if data.len() > out.len() {
                    self.pending = Some(len);
                    return Err(Error::BufferTooSmall);
                }
                out[..data.len()].copy_from_slice(data);
                return Ok(data.len());
            }
        }
    }
    fn max_recv_size(&self) -> usize {
        self.params.map_or(0, Params::mtu)
    }
}

#[cfg(test)]
mod tests;

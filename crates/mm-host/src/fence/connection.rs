//! Messages with descriptors beside them, over a stream between two of our own processes: four bytes of length, then JSON.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::{self, ErrorKind, IoSlice, IoSliceMut, Read};
use std::mem::MaybeUninit;
use std::os::fd::{BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, recvmsg, sendmsg};

/// Much more than any policy needs.
const LONGEST: usize = 4 << 20;

/// The bytes of a message as they travel.
pub(super) fn framed(message: &impl Serialize) -> io::Result<Vec<u8>> {
    let text = serde_json::to_vec(message)?;
    let len = u32::try_from(text.len()).ok().filter(|l| *l as usize <= LONGEST).ok_or(ErrorKind::InvalidInput)?;
    Ok([&len.to_le_bytes()[..], &text].concat())
}

/// The message at the beginning of these bytes, if all of it is there, and how many bytes it takes. `None` inside: it cannot be read.
pub(super) fn complete<T: DeserializeOwned>(bytes: &[u8]) -> Option<(Option<T>, usize)> {
    let (length, rest) = bytes.split_first_chunk::<4>()?;
    let length = u32::from_le_bytes(*length) as usize;
    Some((serde_json::from_slice(rest.get(..length)?).ok(), 4 + length))
}

/// Only with `sendmsg`: the list of calls that may hold already must allow no other one for this. No signal comes if the other side is gone.
pub(super) fn send(to: &UnixStream, message: &impl Serialize, beside: &[BorrowedFd<'_>]) -> io::Result<()> {
    let bytes = framed(message)?;
    let mut space = vec![MaybeUninit::uninit(); SendAncillaryMessage::ScmRights(beside).size()];
    let mut control = SendAncillaryBuffer::new(&mut space);
    if !beside.is_empty() && !control.push(SendAncillaryMessage::ScmRights(beside)) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut sent = 0;
    while sent < bytes.len() {
        match sendmsg(to, &[IoSlice::new(&bytes[sent..])], &mut control, SendFlags::NOSIGNAL) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => {
                sent += n;
                // They went with the first bytes
                control.clear();
            }
            Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// The next message with its descriptors, or `None` if the other side has closed between two messages.
pub(super) fn receive<T: DeserializeOwned>(mut from: &UnixStream) -> io::Result<Option<(T, Vec<OwnedFd>)>> {
    let mut length = [0; 4];
    let mut beside = vec![];
    let mut got = 0;
    while got < length.len() {
        // The most descriptors of one message of Linux
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(253))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let message = match recvmsg(from, &mut [IoSliceMut::new(&mut length[got..])], &mut control, RecvFlags::CMSG_CLOEXEC) {
            Err(rustix::io::Errno::INTR) => continue,
            other => other?,
        };
        for part in control.drain() {
            if let RecvAncillaryMessage::ScmRights(fds) = part {
                beside.extend(fds);
            }
        }
        if message.flags.contains(ReturnFlags::CTRUNC) {
            return Err(io::Error::new(ErrorKind::InvalidData, "not all descriptors arrived"));
        }
        match message.bytes {
            0 if got == 0 => return Ok(None),
            0 => return Err(ErrorKind::UnexpectedEof.into()),
            n => got += n,
        }
    }
    let len = u32::from_le_bytes(length) as usize;
    if len > LONGEST {
        return Err(io::Error::new(ErrorKind::InvalidData, "the message is too long"));
    }
    let mut text = vec![0; len];
    from.read_exact(&mut text)?;
    Ok(Some((serde_json::from_slice(&text)?, beside)))
}

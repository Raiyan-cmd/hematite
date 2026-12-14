//! A small client for Android's device bridge.
//!
//! Only the host side of the protocol is implemented: the local bridge server
//! owns USB, drivers and authorization, and every manufacturer's phone speaks
//! the same thing to it. Requests are length-prefixed ASCII, replies are a
//! four-byte status followed by a length and a payload.

use serde::Serialize;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;
use thiserror::Error;

use crate::{contacts, content, messages, photos};

/// Port the local device bridge listens on.
pub const DEFAULT_ADB_PORT: u16 = 5037;

/// How long to wait for the bridge to accept a connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// How long to wait for a reply once connected.
const IO_TIMEOUT: Duration = Duration::from_secs(15);

/// One phone known to the bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    /// Stable identifier for the device: USB serial, or `host:port` over Wi-Fi.
    pub serial: String,
    /// What the bridge thinks the device is currently doing.
    pub state: DeviceState,
}

/// Connection state of a device as reported by the bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceState {
    /// Connected and authorized; ready to transfer.
    Device,
    /// The user has not yet approved the debugging prompt on the phone.
    Unauthorized,
    /// Connected but not answering.
    Offline,
    /// Booted into the recovery environment.
    Recovery,
    /// In the bootloader, not running Android.
    Bootloader,
    /// Waiting to receive an over-the-air package.
    Sideload,
    /// A state this build does not know, passed through unchanged.
    Other(String),
}

impl DeviceState {
    /// Interpret the bridge's state token.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw {
            "device" => Self::Device,
            "unauthorized" => Self::Unauthorized,
            "offline" => Self::Offline,
            "recovery" => Self::Recovery,
            "bootloader" => Self::Bootloader,
            "sideload" => Self::Sideload,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Whether the device can be used for a transfer right now.
    #[must_use]
    pub fn is_usable(&self) -> bool {
        matches!(self, Self::Device | Self::Recovery)
    }
}

impl fmt::Display for DeviceState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Device => f.write_str("device"),
            Self::Unauthorized => f.write_str("unauthorized"),
            Self::Offline => f.write_str("offline"),
            Self::Recovery => f.write_str("recovery"),
            Self::Bootloader => f.write_str("bootloader"),
            Self::Sideload => f.write_str("sideload"),
            Self::Other(raw) => f.write_str(raw),
        }
    }
}

/// What the phone reports about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FileStat {
    /// Unix mode bits, including the file type.
    pub mode: u32,
    /// Size in bytes.
    pub size: u64,
    /// Last modification time, seconds since the Unix epoch.
    pub modified: u32,
}

impl FileStat {
    /// Whether this entry is a directory.
    #[must_use]
    pub fn is_dir(&self) -> bool {
        self.mode & 0o170_000 == 0o040_000
    }

    /// Whether this entry is a regular file.
    #[must_use]
    pub fn is_file(&self) -> bool {
        self.mode & 0o170_000 == 0o100_000
    }
}

/// Result of running a shell command on a phone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ShellOutput {
    /// Everything the command wrote to standard output.
    pub stdout: String,
    /// Everything it wrote to standard error.
    pub stderr: String,
    /// The command's exit status. Zero means success.
    pub exit_code: u32,
}

impl ShellOutput {
    /// Whether the command reported success.
    #[must_use]
    pub fn is_success(&self) -> bool {
        self.exit_code == 0
    }
}

/// Everything that can go wrong talking to the bridge.
#[derive(Debug, Error)]
pub enum AdbError {
    /// Nothing is listening: the bridge is not installed or not running.
    #[error(
        "the Android device bridge is not answering at {address}. Install Android Platform Tools, \
         then run `adb start-server`."
    )]
    Unavailable {
        /// Where the client looked.
        address: SocketAddr,
        /// The underlying connection failure.
        #[source]
        source: io::Error,
    },

    /// The bridge understood us and said no.
    #[error("the device bridge rejected the request: {0}")]
    Rejected(String),

    /// The reply did not follow the protocol.
    #[error("unexpected reply from the device bridge: {0}")]
    Protocol(String),

    /// Reading or writing failed part way through.
    #[error("talking to the device bridge failed: {0}")]
    Io(#[from] io::Error),
}

/// A client for the host side of the device bridge.
#[derive(Debug, Clone)]
pub struct AdbClient {
    address: SocketAddr,
    connect_timeout: Duration,
    io_timeout: Duration,
}

impl Default for AdbClient {
    fn default() -> Self {
        Self::local()
    }
}

impl AdbClient {
    /// A client for the bridge on this machine.
    #[must_use]
    pub fn local() -> Self {
        Self::new(SocketAddr::from((Ipv4Addr::LOCALHOST, DEFAULT_ADB_PORT)))
    }

    /// A client for a bridge at an explicit address.
    #[must_use]
    pub fn new(address: SocketAddr) -> Self {
        Self {
            address,
            connect_timeout: CONNECT_TIMEOUT,
            io_timeout: IO_TIMEOUT,
        }
    }

    /// Override how long connection attempts and replies may take.
    #[must_use]
    pub fn with_timeouts(mut self, connect: Duration, io: Duration) -> Self {
        self.connect_timeout = connect;
        self.io_timeout = io;
        self
    }

    /// List every device the bridge knows about.
    ///
    /// This includes devices that are authorized, unauthorized, offline or in
    /// the bootloader: callers decide what to do with each state.
    pub fn devices(&self) -> Result<Vec<Device>, AdbError> {
        let payload = self.query("host:devices")?;
        Ok(parse_devices(&payload))
    }

    /// Only the devices that can be used for a transfer.
    pub fn usable_devices(&self) -> Result<Vec<Device>, AdbError> {
        Ok(self
            .devices()?
            .into_iter()
            .filter(|d| d.state.is_usable())
            .collect())
    }

    /// The bridge's own protocol version, useful as a liveness check.
    pub fn server_version(&self) -> Result<u32, AdbError> {
        let payload = self.query("host:version")?;
        u32::from_str_radix(payload.trim(), 16)
            .map_err(|_| AdbError::Protocol(format!("bad version `{payload}`")))
    }

    /// Query a content provider and return its rows.
    /// The shell's `content query` prints one line per row; a failing query
    /// (unknown provider, revoked permission) becomes an error rather than an
    /// empty list, so callers never mistake "denied" for "none".
    pub fn query_rows(
        &self,
        serial: &str,
        uri: &str,
        projection: &[&str],
    ) -> Result<Vec<content::Row>, AdbError> {
        let command = if projection.is_empty() {
            format!("content query --uri {uri}")
        } else {
            format!(
                "content query --uri {uri} --projection {}",
                projection.join(":")
            )
        };
        let output = self.shell(serial, &command)?;
        if !output.is_success() {
            let detail = if output.stderr.trim().is_empty() {
                output.stdout.trim().to_owned()
            } else {
                output.stderr.trim().to_owned()
            };
            return Err(AdbError::Rejected(format!("{uri}: {detail}")));
        }
        Ok(content::parse_rows(&output.stdout))
    }

    /// Every stored phone number with the name attached to it.
    pub fn contacts(&self, serial: &str) -> Result<Vec<contacts::Contact>, AdbError> {
        let rows = self.query_rows(
            serial,
            "content://com.android.contacts/data/phones",
            &["display_name", "data1"],
        )?;
        Ok(contacts::from_rows(&rows))
    }

    /// Every stored text message, oldest position first as the phone returns it.
    pub fn messages(&self, serial: &str) -> Result<Vec<messages::Message>, AdbError> {
        let rows = self.query_rows(
            serial,
            "content://sms",
            &["_id", "address", "date", "type", "body"],
        )?;
        Ok(messages::from_rows(&rows))
    }

    /// Every photo the media library knows about, in its own order.
    pub fn photos(&self, serial: &str) -> Result<Vec<photos::MediaItem>, AdbError> {
        let rows = self.query_rows(
            serial,
            "content://media/external/images/media",
            &["_data", "_size", "date_modified"],
        )?;
        Ok(photos::from_rows(&rows))
    }

    /// Every video the media library knows about, in its own order.
    pub fn videos(&self, serial: &str) -> Result<Vec<photos::MediaItem>, AdbError> {
        let rows = self.query_rows(
            serial,
            "content://media/external/video/media",
            &["_data", "_size", "date_modified"],
        )?;
        Ok(photos::from_rows(&rows))
    }

    /// Run a shell command on one device and collect its output.
    /// Uses the framed shell protocol so the command's exit status survives; a
    /// non-zero status is returned as data, not as a transport error, because
    /// callers often want to inspect it.
    pub fn shell(&self, serial: &str, command: &str) -> Result<ShellOutput, AdbError> {
        if serial.is_empty() {
            return Err(AdbError::Protocol("no device serial given".to_owned()));
        }
        let mut stream = self.connect()?;
        self.open_transport(&mut stream, serial)?;
        write_request(&mut stream, &format!("shell,v2,raw:{command}"))?;
        expect_okay(&mut stream)?;

        let mut output = ShellOutput::default();
        while let Some((id, payload)) = read_packet(&mut stream)? {
            match id {
                1 => output.stdout.push_str(&String::from_utf8_lossy(&payload)),
                2 => output.stderr.push_str(&String::from_utf8_lossy(&payload)),
                3 => {
                    output.exit_code = payload.first().copied().unwrap_or(0).into();
                    break;
                }
                _ => {}
            }
        }
        Ok(output)
    }

    fn open_transport(&self, stream: &mut TcpStream, serial: &str) -> Result<(), AdbError> {
        write_request(stream, &format!("host:transport:{serial}"))?;
        expect_okay(stream)
    }

    /// Ask the device about a file. `None` means it does not exist.
    pub fn stat(&self, serial: &str, path: &str) -> Result<Option<FileStat>, AdbError> {
        let mut stream = self.connect()?;
        self.open_transport(&mut stream, serial)?;
        write_request(&mut stream, "sync:")?;
        expect_okay(&mut stream)?;

        write_sync_request(&mut stream, *b"STAT", path)?;
        let reply = read_exact_array::<16>(&mut stream)?;
        if &reply[0..4] == b"FAIL" {
            let length = u32::from_le_bytes([reply[4], reply[5], reply[6], reply[7]]) as usize;
            let mut message = vec![0_u8; length.min(4096)];
            stream.read_exact(&mut message)?;
            return Err(AdbError::Rejected(
                String::from_utf8_lossy(&message).into_owned(),
            ));
        }
        if &reply[0..4] != b"STAT" {
            return Err(AdbError::Protocol(format!(
                "expected STAT, got {:?}",
                String::from_utf8_lossy(&reply[0..4])
            )));
        }
        let mode = u32::from_le_bytes([reply[4], reply[5], reply[6], reply[7]]);
        if mode == 0 {
            return Ok(None);
        }
        Ok(Some(FileStat {
            mode,
            size: u32::from_le_bytes([reply[8], reply[9], reply[10], reply[11]]) as u64,
            modified: u32::from_le_bytes([reply[12], reply[13], reply[14], reply[15]]),
        }))
    }

    /// Copy one file from the phone into `writer`, returning the bytes written.
    ///
    /// Data streams through in chunks; nothing is buffered whole, so a 4 GB
    /// video costs the same memory as a text file.
    pub fn pull_to<W: Write>(
        &self,
        serial: &str,
        remote: &str,
        writer: &mut W,
    ) -> Result<u64, AdbError> {
        let mut stream = self.connect()?;
        self.open_transport(&mut stream, serial)?;
        write_request(&mut stream, "sync:")?;
        expect_okay(&mut stream)?;
        write_sync_request(&mut stream, *b"RECV", remote)?;

        let mut total = 0_u64;
        let mut buffer = vec![0_u8; 64 * 1024];
        loop {
            let header = read_exact_array::<8>(&mut stream)?;
            let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
            match &header[0..4] {
                b"DATA" => {
                    let mut remaining = length;
                    while remaining > 0 {
                        let want = remaining.min(buffer.len());
                        stream.read_exact(&mut buffer[..want])?;
                        writer.write_all(&buffer[..want]).map_err(AdbError::Io)?;
                        remaining -= want;
                        total += want as u64;
                    }
                }
                b"DONE" => break,
                b"FAIL" => {
                    let mut message = vec![0_u8; length.min(4096)];
                    stream.read_exact(&mut message)?;
                    return Err(AdbError::Rejected(
                        String::from_utf8_lossy(&message).into_owned(),
                    ));
                }
                other => {
                    return Err(AdbError::Protocol(format!(
                        "unexpected sync packet {:?}",
                        String::from_utf8_lossy(other)
                    )));
                }
            }
        }
        Ok(total)
    }

    fn query(&self, service: &str) -> Result<String, AdbError> {
        let mut stream = self.connect()?;
        write_request(&mut stream, service)?;
        read_reply(&mut stream)
    }

    fn connect(&self) -> Result<TcpStream, AdbError> {
        let stream =
            TcpStream::connect_timeout(&self.address, self.connect_timeout).map_err(|source| {
                AdbError::Unavailable {
                    address: self.address,
                    source,
                }
            })?;
        stream
            .set_read_timeout(Some(self.io_timeout))
            .map_err(AdbError::Io)?;
        stream
            .set_write_timeout(Some(self.io_timeout))
            .map_err(AdbError::Io)?;
        let _ = stream.set_nodelay(true);
        Ok(stream)
    }
}

/// Send one length-prefixed request the way the bridge expects.
fn write_request(stream: &mut TcpStream, service: &str) -> Result<(), AdbError> {
    if service.len() > 0xffff {
        return Err(AdbError::Protocol("request too long".to_owned()));
    }
    let message = format!("{:04x}{service}", service.len());
    stream.write_all(message.as_bytes())?;
    stream.flush()?;
    Ok(())
}

/// Read a four-byte status, then the length-prefixed payload that follows it.
fn read_reply(stream: &mut TcpStream) -> Result<String, AdbError> {
    let status = read_exact_array::<4>(stream)?;
    match &status {
        b"OKAY" => {
            let length = read_hex_length(stream)?;
            let mut payload = vec![0_u8; length];
            stream.read_exact(&mut payload)?;
            String::from_utf8(payload)
                .map_err(|_| AdbError::Protocol("reply was not valid UTF-8".to_owned()))
        }
        b"FAIL" => {
            let length = read_hex_length(stream)?;
            let mut payload = vec![0_u8; length];
            stream.read_exact(&mut payload)?;
            Err(AdbError::Rejected(
                String::from_utf8_lossy(&payload).into_owned(),
            ))
        }
        other => Err(AdbError::Protocol(format!(
            "expected OKAY or FAIL, got {:?}",
            String::from_utf8_lossy(other)
        ))),
    }
}

/// Frame one sync-protocol request: four-byte id, little-endian length, path.
fn write_sync_request(stream: &mut TcpStream, id: [u8; 4], path: &str) -> Result<(), AdbError> {
    stream.write_all(&id)?;
    stream.write_all(&(path.len() as u32).to_le_bytes())?;
    stream.write_all(path.as_bytes())?;
    stream.flush()?;
    Ok(())
}

/// Read a bare status word, used when a transport switch has no payload.
fn expect_okay(stream: &mut TcpStream) -> Result<(), AdbError> {
    let status = read_exact_array::<4>(stream)?;
    match &status {
        b"OKAY" => Ok(()),
        b"FAIL" => {
            let length = read_hex_length(stream)?;
            let mut payload = vec![0_u8; length];
            stream.read_exact(&mut payload)?;
            Err(AdbError::Rejected(
                String::from_utf8_lossy(&payload).into_owned(),
            ))
        }
        other => Err(AdbError::Protocol(format!(
            "expected OKAY or FAIL, got {:?}",
            String::from_utf8_lossy(other)
        ))),
    }
}

/// Read one framed shell packet: kind byte, little-endian length, payload.
///
/// A clean end of stream is `None`; anything else is an error.
fn read_packet(stream: &mut TcpStream) -> Result<Option<(u8, Vec<u8>)>, AdbError> {
    let mut header = [0_u8; 5];
    match stream.read_exact(&mut header) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(err) => return Err(AdbError::Io(err)),
    }
    let length = u32::from_le_bytes([header[1], header[2], header[3], header[4]]) as usize;
    let mut payload = vec![0_u8; length];
    stream.read_exact(&mut payload)?;
    Ok(Some((header[0], payload)))
}

fn read_hex_length(stream: &mut TcpStream) -> Result<usize, AdbError> {
    let raw = read_exact_array::<4>(stream)?;
    let text = std::str::from_utf8(&raw)
        .map_err(|_| AdbError::Protocol("length prefix was not ASCII".to_owned()))?;
    usize::from_str_radix(text, 16)
        .map_err(|_| AdbError::Protocol(format!("bad length prefix `{text}`")))
}

fn read_exact_array<const N: usize>(stream: &mut TcpStream) -> Result<[u8; N], AdbError> {
    let mut buffer = [0_u8; N];
    stream.read_exact(&mut buffer)?;
    Ok(buffer)
}

/// Parse the `host:devices` payload: one `serial<TAB>state` per line.
fn parse_devices(payload: &str) -> Vec<Device> {
    payload
        .lines()
        .map(|line| line.trim_end())
        .filter(|line| !line.trim().is_empty())
        .map(|line| match line.split_once('\t') {
            Some((serial, state)) => Device {
                serial: serial.trim().to_owned(),
                state: DeviceState::parse(state.trim()),
            },
            None => Device {
                serial: line.trim().to_owned(),
                state: DeviceState::Offline,
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    /// Start a fake bridge that answers exactly one request.
    fn fake_bridge(reply: String) -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let address = listener.local_addr().expect("addr");
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                // Drain the request first: answering before reading lets the
                // close arrive as a reset and throw the reply away.
                let _ = read_request(&mut stream);
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.flush();
            }
        });
        address
    }

    fn frame(payload: &str) -> String {
        format!("OKAY{:04x}{payload}", payload.len())
    }

    #[test]
    fn lists_devices_and_states() {
        let address = fake_bridge(frame("R58M1234\tdevice\nemulator-5554\tunauthorized\n"));
        let client =
            AdbClient::new(address).with_timeouts(Duration::from_secs(2), Duration::from_secs(2));
        let devices = client.devices().expect("devices");
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].serial, "R58M1234");
        assert_eq!(devices[0].state, DeviceState::Device);
        assert!(devices[0].state.is_usable());
        assert_eq!(devices[1].state, DeviceState::Unauthorized);
        assert!(!devices[1].state.is_usable());
    }

    #[test]
    fn unknown_states_are_preserved() {
        let address = fake_bridge(frame("abc\trescue\n"));
        let client =
            AdbClient::new(address).with_timeouts(Duration::from_secs(2), Duration::from_secs(2));
        let devices = client.devices().expect("devices");
        assert_eq!(devices[0].state, DeviceState::Other("rescue".to_owned()));
        assert_eq!(devices[0].state.to_string(), "rescue");
    }

    #[test]
    fn a_rejected_request_is_an_error_not_an_empty_list() {
        let address = fake_bridge("FAIL0009nope nope".to_owned());
        let client =
            AdbClient::new(address).with_timeouts(Duration::from_secs(2), Duration::from_secs(2));
        let err = client.devices().expect_err("must fail");
        assert!(matches!(err, AdbError::Rejected(ref m) if m.contains("nope")));
    }

    #[test]
    fn missing_bridge_explains_what_to_do() {
        // Port 1 is reserved and will refuse the connection.
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
        let client = AdbClient::new(address)
            .with_timeouts(Duration::from_millis(500), Duration::from_millis(500));
        let err = client.devices().expect_err("must fail");
        let text = err.to_string();
        assert!(text.contains("not answering"), "unhelpful: {text}");
        assert!(text.contains("adb start-server"), "no remedy: {text}");
    }

    fn read_request(stream: &mut TcpStream) -> String {
        let mut length_buf = [0_u8; 4];
        stream.read_exact(&mut length_buf).expect("length");
        let length = usize::from_str_radix(std::str::from_utf8(&length_buf).expect("ascii"), 16)
            .expect("hex");
        let mut payload = vec![0_u8; length];
        stream.read_exact(&mut payload).expect("payload");
        String::from_utf8(payload).expect("utf8")
    }

    /// A bridge that accepts a transport switch, then a framed shell command.
    fn fake_shell_bridge(packets: Vec<(u8, Vec<u8>)>) -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let address = listener.local_addr().expect("addr");
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let first = read_request(&mut stream);
                assert!(
                    first.starts_with("host:transport:"),
                    "first request: {first}"
                );
                let _ = stream.write_all(b"OKAY");
                let second = read_request(&mut stream);
                assert!(
                    second.starts_with("shell,v2,raw:"),
                    "second request: {second}"
                );
                let _ = stream.write_all(b"OKAY");
                for (id, payload) in packets {
                    let mut frame = Vec::with_capacity(5 + payload.len());
                    frame.push(id);
                    frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                    frame.extend_from_slice(&payload);
                    let _ = stream.write_all(&frame);
                }
                let _ = stream.flush();
            }
        });
        address
    }

    /// A bridge that accepts a transport switch, then serves one file.
    fn fake_pull_bridge(payload: Vec<u8>) -> SocketAddr {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let address = listener.local_addr().expect("addr");
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = read_request(&mut stream);
                let _ = stream.write_all(b"OKAY");
                let _ = read_request(&mut stream);
                let _ = stream.write_all(b"OKAY");

                let mut header = [0_u8; 8];
                if stream.read_exact(&mut header).is_ok() {
                    let length =
                        u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
                    let mut path = vec![0_u8; length];
                    let _ = stream.read_exact(&mut path);
                }

                for chunk in payload.chunks(3) {
                    let mut frame = Vec::new();
                    frame.extend_from_slice(b"DATA");
                    frame.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
                    frame.extend_from_slice(chunk);
                    let _ = stream.write_all(&frame);
                }
                let mut done = Vec::new();
                done.extend_from_slice(b"DONE");
                done.extend_from_slice(&0_u32.to_le_bytes());
                let _ = stream.write_all(&done);
                let _ = stream.flush();
            }
        });
        address
    }

    #[test]
    fn pulls_a_file_through_the_sync_protocol() {
        let address = fake_pull_bridge(b"hello world".to_vec());
        let client =
            AdbClient::new(address).with_timeouts(Duration::from_secs(2), Duration::from_secs(2));
        let mut out = Vec::new();
        let written = client
            .pull_to("R58M1234", "/sdcard/a.txt", &mut out)
            .expect("pull");
        assert_eq!(written, 11);
        assert_eq!(out, b"hello world");
    }

    #[test]
    fn shell_collects_output_and_exit_code() {
        let address = fake_shell_bridge(vec![
            (1, b"Pixel 8\n".to_vec()),
            (2, b"warning\n".to_vec()),
            (3, vec![0]),
        ]);
        let client =
            AdbClient::new(address).with_timeouts(Duration::from_secs(2), Duration::from_secs(2));
        let out = client
            .shell("R58M1234", "getprop ro.product.model")
            .expect("shell");
        assert_eq!(out.stdout, "Pixel 8\n");
        assert_eq!(out.stderr, "warning\n");
        assert_eq!(out.exit_code, 0);
        assert!(out.is_success());
    }

    #[test]
    fn shell_preserves_a_failing_exit_code() {
        let address = fake_shell_bridge(vec![(2, b"no such file\n".to_vec()), (3, vec![7])]);
        let client =
            AdbClient::new(address).with_timeouts(Duration::from_secs(2), Duration::from_secs(2));
        let out = client.shell("R58M1234", "cat /nope").expect("shell");
        assert_eq!(out.exit_code, 7);
        assert!(!out.is_success());
        assert!(out.stderr.contains("no such file"));
    }

    #[test]
    fn shell_refuses_an_empty_serial() {
        let client = AdbClient::local();
        let err = client.shell("", "id").expect_err("must fail");
        assert!(matches!(err, AdbError::Protocol(_)));
    }

    #[test]
    fn parses_empty_payload() {
        assert!(parse_devices("").is_empty());
    }

    #[test]
    fn parses_line_without_state_as_offline() {
        let devices = parse_devices("serial-only\n");
        assert_eq!(devices[0].state, DeviceState::Offline);
    }
}

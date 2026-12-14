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

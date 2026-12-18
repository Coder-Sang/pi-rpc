//! Runtime selection preserves a statically typed triple in every variant.
use super::Config;
#[cfg(any(
    feature = "pi_1_3",
    feature = "pi_1_4",
    feature = "pi_1_5",
    feature = "pi_1_6",
    feature = "pi_1_7",
    feature = "pi_1_8",
    feature = "pi_1_9",
    feature = "pi_1_10"
))]
use super::{PiClient, PiConnection, PiEvents};
use crate::{ConnectionInfo, Error, Result, Transport, version};

/// An automatically selected connection. Match once to obtain typed handles.
#[non_exhaustive]
pub enum AutoConnection {
    #[cfg(feature = "pi_1_3")]
    V1_3 {
        client: PiClient<crate::Pi13>,
        events: PiEvents<crate::Pi13>,
        connection: PiConnection<crate::Pi13>,
    },
    #[cfg(feature = "pi_1_4")]
    V1_4 {
        client: PiClient<crate::Pi14>,
        events: PiEvents<crate::Pi14>,
        connection: PiConnection<crate::Pi14>,
    },
    #[cfg(feature = "pi_1_5")]
    V1_5 {
        client: PiClient<crate::Pi15>,
        events: PiEvents<crate::Pi15>,
        connection: PiConnection<crate::Pi15>,
    },
    #[cfg(feature = "pi_1_6")]
    V1_6 {
        client: PiClient<crate::Pi16>,
        events: PiEvents<crate::Pi16>,
        connection: PiConnection<crate::Pi16>,
    },
    #[cfg(feature = "pi_1_7")]
    V1_7 {
        client: PiClient<crate::Pi17>,
        events: PiEvents<crate::Pi17>,
        connection: PiConnection<crate::Pi17>,
    },
    #[cfg(feature = "pi_1_8")]
    V1_8 {
        client: PiClient<crate::Pi18>,
        events: PiEvents<crate::Pi18>,
        connection: PiConnection<crate::Pi18>,
    },
    #[cfg(feature = "pi_1_9")]
    V1_9 {
        client: PiClient<crate::Pi19>,
        events: PiEvents<crate::Pi19>,
        connection: PiConnection<crate::Pi19>,
    },
    #[cfg(feature = "pi_1_10")]
    V1_10 {
        client: PiClient<crate::Pi110>,
        events: PiEvents<crate::Pi110>,
        connection: PiConnection<crate::Pi110>,
    },
}

/// Selects an enabled protocol from Transport's concrete declared version.
/// No handshake or I/O tasks are started when admission fails.
pub fn connect_auto(transport: Transport, config: Config) -> Result<AutoConnection> {
    config.validate()?;
    version::enabled(transport.info.version())?;
    #[cfg(any(
        feature = "pi_1_3",
        feature = "pi_1_4",
        feature = "pi_1_5",
        feature = "pi_1_6",
        feature = "pi_1_7",
        feature = "pi_1_8",
        feature = "pi_1_9",
        feature = "pi_1_10"
    ))]
    macro_rules! connect {
        ($profile:ty, $variant:ident) => {{
            let (client, events, connection) =
                PiConnection::<$profile>::connect(transport, config)?;
            Ok(AutoConnection::$variant {
                client,
                events,
                connection,
            })
        }};
    }
    match version::minor(transport.info.version()) {
        #[cfg(feature = "pi_1_3")]
        Some(3) => connect!(crate::Pi13, V1_3),
        #[cfg(feature = "pi_1_4")]
        Some(4) => connect!(crate::Pi14, V1_4),
        #[cfg(feature = "pi_1_5")]
        Some(5) => connect!(crate::Pi15, V1_5),
        #[cfg(feature = "pi_1_6")]
        Some(6) => connect!(crate::Pi16, V1_6),
        #[cfg(feature = "pi_1_7")]
        Some(7) => connect!(crate::Pi17, V1_7),
        #[cfg(feature = "pi_1_8")]
        Some(8) => connect!(crate::Pi18, V1_8),
        #[cfg(feature = "pi_1_9")]
        Some(9) => connect!(crate::Pi19, V1_9),
        #[cfg(feature = "pi_1_10")]
        Some(10) => connect!(crate::Pi110, V1_10),
        _ => unreachable!("enabled protocol checked before dispatch"),
    }
}

impl AutoConnection {
    pub fn info(&self) -> &ConnectionInfo {
        match *self {
            #[cfg(feature = "pi_1_3")]
            Self::V1_3 { ref connection, .. } => connection.info(),
            #[cfg(feature = "pi_1_4")]
            Self::V1_4 { ref connection, .. } => connection.info(),
            #[cfg(feature = "pi_1_5")]
            Self::V1_5 { ref connection, .. } => connection.info(),
            #[cfg(feature = "pi_1_6")]
            Self::V1_6 { ref connection, .. } => connection.info(),
            #[cfg(feature = "pi_1_7")]
            Self::V1_7 { ref connection, .. } => connection.info(),
            #[cfg(feature = "pi_1_8")]
            Self::V1_8 { ref connection, .. } => connection.info(),
            #[cfg(feature = "pi_1_9")]
            Self::V1_9 { ref connection, .. } => connection.info(),
            #[cfg(feature = "pi_1_10")]
            Self::V1_10 { ref connection, .. } => connection.info(),
        }
    }
    pub fn terminal_reason(&self) -> Option<Error> {
        match *self {
            #[cfg(feature = "pi_1_3")]
            Self::V1_3 { ref connection, .. } => connection.terminal_reason(),
            #[cfg(feature = "pi_1_4")]
            Self::V1_4 { ref connection, .. } => connection.terminal_reason(),
            #[cfg(feature = "pi_1_5")]
            Self::V1_5 { ref connection, .. } => connection.terminal_reason(),
            #[cfg(feature = "pi_1_6")]
            Self::V1_6 { ref connection, .. } => connection.terminal_reason(),
            #[cfg(feature = "pi_1_7")]
            Self::V1_7 { ref connection, .. } => connection.terminal_reason(),
            #[cfg(feature = "pi_1_8")]
            Self::V1_8 { ref connection, .. } => connection.terminal_reason(),
            #[cfg(feature = "pi_1_9")]
            Self::V1_9 { ref connection, .. } => connection.terminal_reason(),
            #[cfg(feature = "pi_1_10")]
            Self::V1_10 { ref connection, .. } => connection.terminal_reason(),
        }
    }
    pub async fn wait_terminal(&mut self) -> Error {
        match *self {
            #[cfg(feature = "pi_1_3")]
            Self::V1_3 {
                ref mut connection, ..
            } => connection.wait_terminal().await,
            #[cfg(feature = "pi_1_4")]
            Self::V1_4 {
                ref mut connection, ..
            } => connection.wait_terminal().await,
            #[cfg(feature = "pi_1_5")]
            Self::V1_5 {
                ref mut connection, ..
            } => connection.wait_terminal().await,
            #[cfg(feature = "pi_1_6")]
            Self::V1_6 {
                ref mut connection, ..
            } => connection.wait_terminal().await,
            #[cfg(feature = "pi_1_7")]
            Self::V1_7 {
                ref mut connection, ..
            } => connection.wait_terminal().await,
            #[cfg(feature = "pi_1_8")]
            Self::V1_8 {
                ref mut connection, ..
            } => connection.wait_terminal().await,
            #[cfg(feature = "pi_1_9")]
            Self::V1_9 {
                ref mut connection, ..
            } => connection.wait_terminal().await,
            #[cfg(feature = "pi_1_10")]
            Self::V1_10 {
                ref mut connection, ..
            } => connection.wait_terminal().await,
        }
    }
    pub async fn close(&mut self) -> Error {
        match *self {
            #[cfg(feature = "pi_1_3")]
            Self::V1_3 {
                ref mut connection, ..
            } => connection.close().await,
            #[cfg(feature = "pi_1_4")]
            Self::V1_4 {
                ref mut connection, ..
            } => connection.close().await,
            #[cfg(feature = "pi_1_5")]
            Self::V1_5 {
                ref mut connection, ..
            } => connection.close().await,
            #[cfg(feature = "pi_1_6")]
            Self::V1_6 {
                ref mut connection, ..
            } => connection.close().await,
            #[cfg(feature = "pi_1_7")]
            Self::V1_7 {
                ref mut connection, ..
            } => connection.close().await,
            #[cfg(feature = "pi_1_8")]
            Self::V1_8 {
                ref mut connection, ..
            } => connection.close().await,
            #[cfg(feature = "pi_1_9")]
            Self::V1_9 {
                ref mut connection, ..
            } => connection.close().await,
            #[cfg(feature = "pi_1_10")]
            Self::V1_10 {
                ref mut connection, ..
            } => connection.close().await,
        }
    }
}

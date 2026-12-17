//! Outbound network shared by the backend: [`client`] builds every HTTP client with the proxy of
//! System Settings › HTTP Proxy and the system's trust store, and [`tunnel`] opens TCP
//! connections through that proxy for what reqwest does not carry (WebSockets, database drivers).

pub mod client;
#[cfg(target_os = "macos")]
mod pac;
#[cfg(target_os = "macos")]
pub use pac::system_pac_route;
pub mod tunnel;

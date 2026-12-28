//! Screen implementations for FlySky FS-i6X menu system.

pub mod channels;
pub mod crsf;
pub mod diag;
#[cfg(feature = "dsm-fwd-prog")]
pub mod dsm;
pub mod main_menu;
pub mod mixer;
pub mod model;
#[cfg(feature = "multiswitch")]
pub mod multiswitch;
#[cfg(any(
    feature = "rx-cfg-access",
    feature = "rx-cfg-frsky-gyro",
    feature = "rx-cfg-hott",
    feature = "rx-cfg-futaba-sbus2"
))]
pub mod rx_config;
pub mod setup;
#[cfg(any(feature = "soaring", test))]
pub mod soaring;

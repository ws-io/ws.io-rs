#[cfg(not(target_pointer_width = "64"))]
compile_error!("wsio-core only supports 64-bit targets");

pub mod error;
#[doc(hidden)]
pub mod event;
pub mod packet;
#[cfg(test)]
mod test_support;
pub mod traits;
#[doc(hidden)]
pub mod transport;
#[doc(hidden)]
pub mod types;
#[doc(hidden)]
pub mod utils;

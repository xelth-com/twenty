//! GraphQL operation classification, the metadata model, compiling filters,
//! ordering and pagination into a SQL plan, the cursor codec, and shaping
//! rows into the response. The crate is kept free of I/O and of async so
//! that it is unit-testable with plain vectors and can compile to `wasm32`.

#![forbid(unsafe_code)]

pub mod aggregate;
pub mod args;
pub mod classify;
pub mod cursor;
pub mod document;
pub mod filter;
pub mod group_by;
pub mod leaf;
pub mod metadata;
pub mod model_edit;
pub mod order;
pub mod page;
pub mod people;
pub mod relation;
pub mod select;
#[cfg(test)]
mod test_support;
mod unsupported;

pub use unsupported::{Binds, Rejection, Unsupported};

#[cfg(test)]
mod tests {
    #[test]
    fn package_name_is_crm_core() {
        assert_eq!(env!("CARGO_PKG_NAME"), "crm-core");
    }
}

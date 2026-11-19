//! Postgres access for the gateway: loading metadata, running plans, and
//! reading sessions and signing keys. Everything in the gateway that talks
//! to Postgres goes through this crate.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    #[test]
    fn package_name_is_crm_pg() {
        assert_eq!(env!("CARGO_PKG_NAME"), "crm-pg");
    }
}
